package com.mashimurelay.app.nativecad

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.RectF
import com.caverock.androidsvg.SVG
import java.io.InputStream
import java.util.concurrent.ConcurrentHashMap

object SvgComponentRenderer {

    private val rawSvgTextCache = ConcurrentHashMap<String, String>()
    private val frameSvgCache = ConcurrentHashMap<String, SVG>()
    private val framePictureCache = ConcurrentHashMap<String, android.graphics.Picture>()
    private val bitmapCache = ConcurrentHashMap<String, Bitmap>()

    // Pre-compiled Regex constants (kompilasi 1x saja, hindari alokasi ulang di UI thread)
    private val PATH_FRAME_REGEX = Regex("""<pathFrame\s+id=["']([^"']+)["']""")
    private val FRAMES_BLOCK_REGEX = Regex("""<frames(?:\s+id=["'](\d+)["'])?\s*>(.*?)</frames>""", RegexOption.DOT_MATCHES_ALL)
    private val FRAME_REGEX = Regex("""<frame\s+id=["'](\d+)["']\s*>(.*?)</frame>""", RegexOption.DOT_MATCHES_ALL)
    private val TAG_REGEX = Regex("""<(path|rect|circle|g|ellipse|polygon|polyline|line)\b[^>]*>""", RegexOption.DOT_MATCHES_ALL)
    private val ID_EXTRACT_REGEX = Regex("""\bid=["']([^"']+)["']""")
    private val LIGHT_WHITE_STYLE_REGEX = Regex("""(stroke|fill)\s*:\s*(#ffffff|#f9f9f9|#f8fafc|#fff\b|white\b)""", RegexOption.IGNORE_CASE)
    private val LIGHT_WHITE_ATTR_REGEX = Regex("""(stroke|fill)\s*=\s*(["'])(#ffffff|#f9f9f9|#f8fafc|#fff|white)\2""", RegexOption.IGNORE_CASE)
    private val LIGHT_CYAN_STYLE_REGEX = Regex("""(stroke|fill)\s*:\s*(#00ffff|#0ff\b|cyan\b)""", RegexOption.IGNORE_CASE)
    private val LIGHT_CYAN_ATTR_REGEX = Regex("""(stroke|fill)\s*=\s*(["'])(#00ffff|#0ff|cyan)\2""", RegexOption.IGNORE_CASE)
    private val DISPLAY_ATTR_REGEX = Regex("""\s+display=["'][^"']*["']""")
    private val DISPLAY_NONE_REGEX = Regex("""display\s*:\s*none\s*;?""")
    private val DISPLAY_INLINE_REGEX = Regex("""display\s*:\s*inline\s*;?""")
    private val FILL_STYLE_REGEX = Regex("""fill\s*:\s*[^;"]+""")
    private val OPEN_TAG_REGEX = Regex("""^<(path|rect|circle|g|ellipse|polygon|polyline|line)(\s)""")

    @Synchronized
    fun clearCache() {
        frameSvgCache.clear()
        framePictureCache.clear()
        val bitmapsToRecycle = bitmapCache.values.toList()
        bitmapCache.clear()
        bitmapsToRecycle.forEach { bmp ->
            if (!bmp.isRecycled) bmp.recycle()
        }
    }

    fun getCachedThumbnailBitmap(svgFileName: String, isLightTheme: Boolean = false): Bitmap? {
        val cacheKey = "${svgFileName}_t${if (isLightTheme) "L" else "D"}"
        val cached = bitmapCache[cacheKey]
        return if (cached != null && !cached.isRecycled) cached else null
    }

    fun getRawSvgText(context: Context, svgFileName: String): String? {
        rawSvgTextCache[svgFileName]?.let { return it }

        val altPath = if (svgFileName.endsWith(".svg")) svgFileName else "$svgFileName.svg"
        val candidatePaths = listOf(
            "assets/icons/$svgFileName",
            "assets/icons/$altPath",
            "icons/$svgFileName",
            "icons/$altPath",
            svgFileName,
            altPath
        )

        var stream: InputStream? = null
        for (candidate in candidatePaths) {
            try {
                stream = context.assets.open(candidate)
                if (stream != null) break
            } catch (_: Exception) {}
        }

        if (stream != null) {
            try {
                val text = stream.bufferedReader(Charsets.UTF_8).use { it.readText() }
                rawSvgTextCache[svgFileName] = text
                return text
            } catch (_: Exception) {}
        }
        return null
    }

    fun getSvg(
        context: Context,
        svgFileName: String,
        frameIndex: Int = 0,
        variantIndex: Int = 0,
        lampColor: String = "yellow",
        isLightTheme: Boolean = false
    ): SVG? {
        val themeKey = if (isLightTheme) "L" else "D"
        val cacheKey = "${svgFileName}_f${frameIndex}_v${variantIndex}_c${lampColor.lowercase()}_t$themeKey"
        if (frameSvgCache.containsKey(cacheKey)) {
            return frameSvgCache[cacheKey]
        }

        val raw = getRawSvgText(context, svgFileName) ?: return null
        val processedSvg = applyFrameToSvgString(svgFileName, raw, frameIndex, variantIndex, lampColor, isLightTheme)

        try {
            val svg = SVG.getFromString(processedSvg)
            frameSvgCache[cacheKey] = svg
            return svg
        } catch (_: Exception) {
            try {
                val fallbackSvg = SVG.getFromString(raw)
                frameSvgCache[cacheKey] = fallbackSvg
                return fallbackSvg
            } catch (_: Exception) {}
        }
        return null
    }

    private fun applyFrameToSvgString(
        svgFileName: String,
        rawSvg: String,
        frameIndex: Int,
        variantIndex: Int = 0,
        lampColor: String = "yellow",
        isLightTheme: Boolean = false
    ): String {
        val compKey = svgFileName.substringAfterLast('/').removeSuffix(".svg")
        val compDef = NativeComponentRegistry.get(compKey)
        val compCategory = compDef?.category ?: ""
        val compInfoType = compDef?.infoType ?: ""

        val allManagedIds = mutableSetOf<String>()
        val activeIds = mutableSetOf<String>()
        val lampHex = when (lampColor.lowercase()) {
            "white" -> if (isLightTheme) "#cbd5e1" else "#f8fafc"
            "red" -> "#ef4444"
            "green" -> "#22c55e"
            "blue" -> "#3b82f6"
            else -> "#fbbf24"
        }

        // 1. Kumpulkan seluruh ID path yang dikelola dari NativeComponentRegistry.variantFrames (Clean-Room SVG tanpa <metadata>)
        val vfMap = compDef?.variantFrames ?: emptyMap()
        for ((_, fMap) in vfMap) {
            for ((_, pids) in fMap) {
                allManagedIds.addAll(pids)
            }
        }
        // Fallback legacy <pathFrame> jika ada berkas SVG kustom
        for (m in PATH_FRAME_REGEX.findAll(rawSvg)) {
            allManagedIds.add(m.groupValues[1])
        }

        // Tambahkan ID standar dan varian agar selalu terkendali
        allManagedIds.addAll(listOf(
            "mainPath1", "mainPath2", "mainPath3", "mainFill1", "mainFill2",
            "mainPath1_2", "mainPath2_2", "mainPath1_3", "mainPath2_3",
            "mainPath1_4", "mainPath2_4", "mainPath1_5", "mainPath2_5",
            "mainPath1_6", "mainPath2_6", "textPath1", "textPath2", "textPath3", "textPath4", "mainPath1-8"
        ))

        // Untuk motor dan power sources, textPath1/2/3/4 adalah label sah ("M3~", "L1", "N", dll.)
        val isMotor = compCategory == "motors" || compInfoType.startsWith("motor") || compKey.startsWith("motor") ||
            rawSvg.contains("category=\"motors\"")
        val isSource = compCategory == "sources" || compKey.startsWith("source") || compKey == "generator3ph" ||
            rawSvg.contains("category=\"sources\"")
        if (isMotor || isSource) {
            allManagedIds.remove("textPath1")
            allManagedIds.remove("textPath2")
            allManagedIds.remove("textPath3")
            allManagedIds.remove("textPath4")
        }

        // 2. Ekstrak frame aktif dari NativeComponentRegistry.variantFrames (atau fallback <frames>)
        if (vfMap.isNotEmpty()) {
            val variantBlock = vfMap[variantIndex] ?: vfMap[0] ?: vfMap.values.firstOrNull()
            val framePaths = variantBlock?.get(frameIndex) ?: variantBlock?.get(0) ?: variantBlock?.values?.firstOrNull()
            if (framePaths != null) {
                activeIds.addAll(framePaths)
            }
        } else {
            val framesBlocks = FRAMES_BLOCK_REGEX.findAll(rawSvg).toList()

            if (framesBlocks.isNotEmpty()) {
                var targetBody: String? = null
                for (fb in framesBlocks) {
                    val bId = fb.groupValues[1]
                    if (bId == variantIndex.toString() || (bId.isEmpty() && variantIndex == 0)) {
                        targetBody = fb.groupValues[2]
                        break
                    }
                }
                if (targetBody == null) {
                    targetBody = framesBlocks.first().groupValues[2]
                }

                val frameList = FRAME_REGEX.findAll(targetBody).toList()
                val targetFrame = frameList.find { it.groupValues[1] == frameIndex.toString() } ?: frameList.firstOrNull()

                if (targetFrame != null) {
                    for (pm in PATH_FRAME_REGEX.findAll(targetFrame.groupValues[2])) {
                        activeIds.add(pm.groupValues[1])
                    }
                }
            }
        }

        // 2b. Untuk komponen motor, jangan pernah menampilkan panah statis bawaan SVG
        // (strokePath1, strokePath4, pathFill3..4) karena panah putaran dirender secara dinamis 60fps oleh NativeCanvasView.
        // Namun strokePath2 ("Y"/"1") & strokePath3 ("Δ"/"2") tetap mengikuti variantFrames!
        if (isMotor) {
            val motorStaticArrowIds = setOf("strokePath1", "strokePath4", "pathFill3", "pathFill4")
            allManagedIds.addAll(motorStaticArrowIds)
            activeIds.removeAll(motorStaticArrowIds)

            allManagedIds.add("fillPath1")
            if (frameIndex >= 1) {
                activeIds.add("fillPath1")
            } else {
                activeIds.remove("fillPath1")
            }
        }

        // 3. Fallback jika activeIds kosong
        if (activeIds.isEmpty()) {
            val hasMainFill1 = rawSvg.contains("id=\"mainFill1\"") || rawSvg.contains("id='mainFill1'")
            if (hasMainFill1) {
                activeIds.add("mainPath1")
                if (frameIndex >= 1) activeIds.add("mainFill1")
            } else {
                when (frameIndex) {
                    1 -> activeIds.add("mainPath2")
                    2 -> activeIds.add("mainPath3")
                    else -> activeIds.add("mainPath1")
                }
            }
        }

        // 4. Terapkan display:inline atau display:none ke setiap tag elemen SVG
        val isCoil = compCategory == "coils" || compInfoType == "coil" ||
            compKey.startsWith("coil") || compKey == "flasher" ||
            rawSvg.contains("category=\"coils\"") || rawSvg.contains("type=\"coil\"", ignoreCase = true)
        val effectiveHex = when {
            isMotor && frameIndex == 5 -> "#ef4444"
            isCoil -> "#ef4444"
            else -> lampHex
        }

        val result = TAG_REGEX.replace(rawSvg) { match ->
            val tagText = match.value
            val idMatch = ID_EXTRACT_REGEX.find(tagText)
            val matchedId = idMatch?.groupValues?.get(1)
            if (matchedId != null && allManagedIds.contains(matchedId)) {
                val shouldBeVisible = activeIds.contains(matchedId)
                adjustElementVisibility(tagText, shouldBeVisible, effectiveHex, isMotor && frameIndex == 5)
            } else {
                tagText
            }
        }

        if (!isLightTheme) return result

        // Light Paper Ink Conversion: invert white/near-white (#ffffff, #f9f9f9, #fff, white)
        // and neon cyan (#00ffff) to crisp technical CAD ink (#0f172a / #0284c7)
        return result
            .replace(LIGHT_WHITE_STYLE_REGEX, "$1:#0f172a")
            .replace(LIGHT_WHITE_ATTR_REGEX, "$1=$2#0f172a$2")
            .replace(LIGHT_CYAN_STYLE_REGEX, "$1:#0284c7")
            .replace(LIGHT_CYAN_ATTR_REGEX, "$1=$2#0284c7$2")
    }

    private fun adjustElementVisibility(
        tag: String,
        visible: Boolean,
        lampColorHex: String = "#fbbf24",
        tintFillPath: Boolean = false
    ): String {
        var clean = tag
            .replace(DISPLAY_ATTR_REGEX, "")
            .replace(DISPLAY_NONE_REGEX, "")
            .replace(DISPLAY_INLINE_REGEX, "")

        if (visible && (clean.contains("id=\"mainFill1\"") || clean.contains("id='mainFill1'") ||
                (tintFillPath && (clean.contains("id=\"fillPath1\"") || clean.contains("id='fillPath1'"))))) {
            clean = clean.replace(FILL_STYLE_REGEX, "fill:$lampColorHex")
        }

        // Sanitasi: Hilangkan stroke kuning statis Inkscape pada garis sakelar mekanis agar tidak mengecoh visual arus
        if (clean.contains("stroke:#ffff00") || clean.contains("stroke: #ffff00")) {
            val isLampOrSource = lampColorHex.isNotEmpty() && (clean.contains("mainFill") || clean.contains("lamp"))
            if (!isLampOrSource) {
                clean = clean.replace("stroke:#ffff00", "stroke:#ffffff")
                    .replace("stroke: #ffff00", "stroke: #ffffff")
            }
        }

        return if (visible) {
            if (clean.contains("style=\"")) {
                clean.replace("style=\"", "style=\"display:inline;")
            } else if (clean.contains("style='")) {
                clean.replace("style='", "style='display:inline;")
            } else {
                OPEN_TAG_REGEX.replaceFirst(clean, "<$1 display=\"inline\"$2")
            }
        } else {
            var hidden = OPEN_TAG_REGEX.replaceFirst(clean, "<$1 display=\"none\"$2")
            if (hidden.contains("style=\"")) {
                hidden = hidden.replace("style=\"", "style=\"display:none;")
            } else if (hidden.contains("style='")) {
                hidden = hidden.replace("style='", "style='display:none;")
            }
            hidden
        }
    }

    fun getPicture(
        context: Context,
        svgFileName: String,
        widthPx: Int,
        heightPx: Int,
        frameIndex: Int = 0,
        variantIndex: Int = 0,
        lampColor: String = "yellow",
        isLightTheme: Boolean = false
    ): android.graphics.Picture? {
        val themeKey = if (isLightTheme) "L" else "D"
        val cacheKey = "${svgFileName}_f${frameIndex}_v${variantIndex}_c${lampColor.lowercase()}_t${themeKey}_${widthPx}x${heightPx}"
        if (framePictureCache.containsKey(cacheKey)) {
            return framePictureCache[cacheKey]
        }

        val svg = getSvg(context, svgFileName, frameIndex, variantIndex, lampColor, isLightTheme) ?: return null
        return try {
            val w = widthPx.coerceAtLeast(1)
            val h = heightPx.coerceAtLeast(1)
            val pic = synchronized(svg) {
                svg.renderToPicture(w, h)
            }
            framePictureCache[cacheKey] = pic
            pic
        } catch (_: Exception) {
            null
        }
    }

    fun render(
        context: Context,
        canvas: Canvas,
        svgFileName: String,
        left: Float,
        top: Float,
        width: Float,
        height: Float,
        frameIndex: Int = 0,
        variantIndex: Int = 0,
        lampColor: String = "yellow",
        isLightTheme: Boolean = false
    ): Boolean {
        val w = width.toInt()
        val h = height.toInt()
        val pic = getPicture(context, svgFileName, w, h, frameIndex, variantIndex, lampColor, isLightTheme)
        if (pic != null) {
            canvas.save()
            canvas.translate(left, top)
            canvas.drawPicture(pic)
            canvas.restore()
            return true
        }

        val svg = getSvg(context, svgFileName, frameIndex, variantIndex, lampColor, isLightTheme) ?: return false
        val rect = RectF(left, top, left + width, top + height)
        svg.renderToCanvas(canvas, rect)
        return true
    }

    fun getThumbnailBitmap(context: Context, svgFileName: String, sizePx: Int = 160, isLightTheme: Boolean = false): Bitmap? {
        val cacheKey = "${svgFileName}_t${if (isLightTheme) "L" else "D"}"
        bitmapCache[cacheKey]?.let { cached ->
            if (!cached.isRecycled) return cached
        }
        val svg = getSvg(context, svgFileName, frameIndex = 0, variantIndex = 0, isLightTheme = isLightTheme) ?: return null

        val finalBitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        val finalCanvas = Canvas(finalBitmap)

        synchronized(svg) {
            var scratchBitmap: Bitmap? = null
            try {
                val viewBox = svg.documentViewBox
                if (viewBox == null) {
                    val docW = if (svg.documentWidth > 0f) svg.documentWidth else 120f
                    val docH = if (svg.documentHeight > 0f) svg.documentHeight else 120f
                    svg.setDocumentViewBox(0f, 0f, docW, docH)
                }
                svg.documentPreserveAspectRatio = com.caverock.androidsvg.PreserveAspectRatio.LETTERBOX

                val scratchSize = 256
                val scratchPad = 20f
                scratchBitmap = Bitmap.createBitmap(scratchSize, scratchSize, Bitmap.Config.ARGB_8888)
                val scratchCanvas = Canvas(scratchBitmap)
                val renderRect = RectF(scratchPad, scratchPad, scratchSize - scratchPad, scratchSize - scratchPad)
                svg.renderToCanvas(scratchCanvas, renderRect)

                val inkBounds = findNonTransparentBounds(scratchBitmap)
                if (inkBounds != null && inkBounds.width() > 2 && inkBounds.height() > 2) {
                    val paddingRatio = 0.14f
                    val availableSize = sizePx * (1f - paddingRatio * 2f)
                    val inkW = inkBounds.width().toFloat()
                    val inkH = inkBounds.height().toFloat()
                    val scale = minOf(availableSize / inkW, availableSize / inkH)
                    val destW = inkW * scale
                    val destH = inkH * scale

                    val destLeft = (sizePx - destW) * 0.5f
                    val destTop = (sizePx - destH) * 0.5f
                    val destRect = RectF(destLeft, destTop, destLeft + destW, destTop + destH)

                    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG or android.graphics.Paint.FILTER_BITMAP_FLAG)
                    finalCanvas.drawBitmap(scratchBitmap, inkBounds, destRect, paint)
                } else {
                    val padPx = sizePx * 0.14f
                    val fallbackRect = RectF(padPx, padPx, sizePx - padPx, sizePx - padPx)
                    svg.renderToCanvas(finalCanvas, fallbackRect)
                }
            } catch (_: Exception) {
                val padPx = sizePx * 0.14f
                val fallbackRect = RectF(padPx, padPx, sizePx - padPx, sizePx - padPx)
                svg.renderToCanvas(finalCanvas, fallbackRect)
            } finally {
                if (scratchBitmap != null && !scratchBitmap.isRecycled) {
                    scratchBitmap.recycle()
                }
            }
        }

        bitmapCache[cacheKey] = finalBitmap
        return finalBitmap
    }

    private fun findNonTransparentBounds(bitmap: Bitmap, alphaThreshold: Int = 12): android.graphics.Rect? {
        val w = bitmap.width
        val h = bitmap.height
        val pixels = IntArray(w * h)
        bitmap.getPixels(pixels, 0, w, 0, 0, w, h)

        var minX = w
        var minY = h
        var maxX = -1
        var maxY = -1

        for (y in 0 until h) {
            val rowOffset = y * w
            for (x in 0 until w) {
                val alpha = (pixels[rowOffset + x] ushr 24) and 0xFF
                if (alpha > alphaThreshold) {
                    if (x < minX) minX = x
                    if (x > maxX) maxX = x
                    if (y < minY) minY = y
                    if (y > maxY) maxY = y
                }
            }
        }

        return if (maxX >= minX && maxY >= minY) {
            android.graphics.Rect(minX, minY, maxX + 1, maxY + 1)
        } else {
            null
        }
    }
}
