package com.mashimurelay.app

import com.mashimurelay.app.nativecad.AssignmentKit
import com.mashimurelay.app.nativecad.NativeComponentRegistry
import com.mashimurelay.app.nativecad.NativeConnector
import com.mashimurelay.app.nativecad.NativeElement
import com.mashimurelay.app.nativecad.NativeSimulationEngine
import com.mashimurelay.app.nativecad.Potential
import com.mashimurelay.app.nativecad.RouteOrientation
import com.mashimurelay.app.nativecad.WorkspaceManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.BeforeClass
import org.junit.Test
import java.io.File

class SimulationAndParserTest {

    companion object {
        @JvmStatic
        @BeforeClass
        fun loadComponentRegistry() {
            val candidates = listOf(
                File("src/main/assets/components.json"),
                File("app/src/main/assets/components.json")
            )
            val jsonFile = candidates.firstOrNull { it.exists() }
                ?: error("components.json tidak ditemukan dari working dir: ${File(".").absolutePath}")
            NativeComponentRegistry.loadFromJsonString(jsonFile.readText(Charsets.UTF_8), forceReload = true)
            assertNotNull("sourceL1L2L3N harus termuat", NativeComponentRegistry.get("sourceL1L2L3N"))
            assertNotNull("motor3ph harus termuat", NativeComponentRegistry.get("motor3ph"))
        }
    }

    @Test
    fun dolStarter_selfHoldingAndStop() {
        val engine = NativeSimulationEngine()

        val pwr = NativeElement(1, "sourceL1L2L3N", "-L1L2L3N", "", 150f, 60f)
        val qm = NativeElement(2, "motorBreaker3p", "-QM1", "", 150f, 210f)
        val km = NativeElement(3, "contactor3p", "-KM1", "", 150f, 360f)
        val fr = NativeElement(4, "overload3p", "-FR1", "", 150f, 510f)
        val m = NativeElement(5, "motor3ph", "-M1", "", 150f, 690f)
        val sbStop = NativeElement(6, "buttonNC", "-SB1", "Stop", 330f, 210f)
        val sbStart = NativeElement(7, "buttonNO", "-SB2", "Start", 330f, 360f)
        val coilKm = NativeElement(8, "coil", "-KM1", "", 330f, 510f)
        val kmAuxNo = NativeElement(10, "contactNO", "-KM1", "13-14", 240f, 360f)

        val elements = listOf(pwr, qm, km, fr, m, sbStop, sbStart, kmAuxNo, coilKm)
        val connectors = listOf(
            // Power circuit
            NativeConnector(1, 1, 0, 2, 0),
            NativeConnector(2, 1, 1, 2, 2),
            NativeConnector(3, 1, 2, 2, 4),
            NativeConnector(4, 2, 1, 3, 0),
            NativeConnector(5, 2, 3, 3, 2),
            NativeConnector(6, 2, 5, 3, 4),
            NativeConnector(7, 3, 1, 4, 0),
            NativeConnector(8, 3, 3, 4, 2),
            NativeConnector(9, 3, 5, 4, 4),
            NativeConnector(10, 4, 1, 5, 0),
            NativeConnector(11, 4, 3, 5, 1),
            NativeConnector(12, 4, 5, 5, 2),
            // Control circuit with self-holding latch
            NativeConnector(13, 1, 0, 6, 0),
            NativeConnector(14, 6, 1, 7, 0),
            NativeConnector(15, 6, 1, 10, 0),
            NativeConnector(16, 7, 1, 8, 0),
            NativeConnector(17, 10, 1, 8, 0),
            NativeConnector(18, 8, 1, 1, 3)
        )

        engine.setSwitchPosition(qm.id, 1)

        // 1. Awal: motor dan koil mati
        val idle = engine.step(elements, connectors, 16L)
        assertFalse("Tidak boleh short circuit saat idle", idle.shortCircuit)
        assertEquals(0, idle.elementFrames[coilKm.id])
        assertEquals(0, idle.elementFrames[m.id])

        // 2. Tekan SB2 Start -> koil & motor aktif
        engine.setButtonPressed(sbStart.id, true)
        val started = engine.step(elements, connectors, 16L)
        assertFalse("Tidak boleh short circuit saat start", started.shortCircuit)
        assertEquals("Koil KM1 harus aktif", 1, started.elementFrames[coilKm.id])
        assertTrue("Motor 3-fasa harus berputar", (started.elementFrames[m.id] ?: 0) in 1..4)

        // 3. Lepas SB2 -> tetap mengunci (self-holding melalui KM1 NO)
        engine.setButtonPressed(sbStart.id, false)
        val latched = engine.step(elements, connectors, 16L)
        assertEquals("Koil KM1 harus tetap mengunci setelah Start dilepas", 1, latched.elementFrames[coilKm.id])
        assertTrue("Motor harus tetap berputar", (latched.elementFrames[m.id] ?: 0) in 1..4)

        // 4. Tekan SB1 Stop -> koil & motor berhenti
        engine.setButtonPressed(sbStop.id, true)
        val stopped = engine.step(elements, connectors, 16L)
        assertEquals("Koil KM1 harus mati saat Stop ditekan", 0, stopped.elementFrames[coilKm.id])
        assertEquals("Motor harus berhenti saat Stop ditekan", 0, stopped.elementFrames[m.id])
    }

    @Test
    fun sourceL1L2L3N_singlePhaseFlowingWires() {
        val engine = NativeSimulationEngine()

        val pwr = NativeElement(1, "sourceL1L2L3N", "-L1L2L3N", "", 150f, 60f)
        val lamp = NativeElement(2, "lamp", "-HL1", "", 150f, 240f)
        // Pasang lampu 1-fasa antara pin 1 (L2) dan pin 3 (N)
        val wirePhase = NativeConnector(1, 1, 1, 2, 0)
        val wireNeutral = NativeConnector(2, 2, 1, 1, 3)

        val res = engine.step(listOf(pwr, lamp), listOf(wirePhase, wireNeutral), 16L)
        assertFalse("Lampu L2-N tidak boleh dianggap hubung singkat", res.shortCircuit)
        assertEquals("Lampu L2-N harus menyala", 1, res.elementFrames[lamp.id])
        assertTrue("Kawat fasa L2 ke lampu harus tercatat mengalirkan arus", res.flowingConnectors.contains(wirePhase.id))
        assertTrue("Kawat lampu ke netral N harus tercatat mengalirkan arus", res.flowingConnectors.contains(wireNeutral.id))
    }

    @Test
    fun shortCircuit_tripsBreakerBeforeGlobalFault() {
        val engine = NativeSimulationEngine()

        val l1 = NativeElement(1, "sourceL1", "-L1", "", 100f, 60f)
        val mcb = NativeElement(2, "breaker1p", "-Q1", "", 100f, 180f)
        val n = NativeElement(3, "sourceN", "-N", "", 100f, 320f)
        val elements = listOf(l1, mcb, n)
        val connectors = listOf(
            NativeConnector(1, 1, 0, 2, 0),
            NativeConnector(2, 2, 1, 3, 0)
        )

        engine.setSwitchPosition(mcb.id, 1) // Tutup MCB pada jalur hubung singkat langsung
        // MCB memiliki waktu trip alami ~0.9 detik agar visual hubung singkat terlihat
        val res1 = engine.step(elements, connectors, 1000L)

        assertTrue(
            "MCB harus trip saat terjadi hubung singkat fasa-netral",
            res1.newlyTrippedBreakers.contains(mcb.id) || res1.trippedBreakerTags.contains("-Q1")
        )

        val res2 = engine.step(elements, connectors, 16L)
        assertFalse("Setelah MCB trip, jalur hubung singkat harus terputus aman", res2.shortCircuit)
        assertEquals("Posisi manual MCB harus otomatis kembali ke OFF (0)", 0, engine.manualStates[mcb.id])
    }

    @Test
    fun smrlRoundTrip_preservesPositionsPinsAndKit() {
        val activeCanvasKit = AssignmentKit(
            enabled = true,
            name = "Kit Kanvas Aktif",
            allowedComponents = listOf("coil")
        )
        WorkspaceManager.currentAssignmentKit = activeCanvasKit

        val exportedKit = AssignmentKit(
            enabled = true,
            name = "Kit Praktikum DOL",
            allowedComponents = listOf("sourceL1", "sourceN", "buttonNO", "lamp")
        )
        val el1 = NativeElement(
            id = 1,
            svgData = "lamp",
            tag = "-HL1",
            comment = "Indikator Jalan",
            x = 240f,
            y = 360f,
            rotation = 1,
            terminalTags = mutableListOf("X1A", "X2B"),
            lampColor = "green",
            locked = true,
            teacherLocked = true
        )
        val el2 = NativeElement(
            id = 2,
            svgData = "sourceL1",
            tag = "-L1",
            x = 120f,
            y = 60f
        )
        val conn = NativeConnector(
            id = 10,
            elem1Id = 2,
            node1Idx = 0,
            elem2Id = 1,
            node2Idx = 0,
            routeOrientation = RouteOrientation.V_H_V,
            mStart = 15f,
            mCenter = 45f,
            mEnd = -10f
        )

        val json = WorkspaceManager.serializeCircuit(listOf(el1, el2), listOf(conn), exportedKit)
        val loaded = WorkspaceManager.deserializeCircuitWithKit(json)

        assertEquals(2, loaded.elements.size)
        assertEquals(1, loaded.connectors.size)

        val restoredEl = loaded.elements.first { it.id == 1 }
        assertEquals(240f, restoredEl.x, 0.01f)
        assertEquals(360f, restoredEl.y, 0.01f)
        assertEquals(1, restoredEl.canonicalRotation)
        assertEquals(listOf("X1A", "X2B"), restoredEl.terminalTags)
        assertEquals("green", restoredEl.lampColor)
        assertTrue(restoredEl.teacherLocked)

        val restoredConn = loaded.connectors.first()
        assertEquals(RouteOrientation.V_H_V, restoredConn.routeOrientation)
        assertEquals(15f, restoredConn.mStart, 0.01f)
        assertEquals(45f, restoredConn.mCenter, 0.01f)
        assertEquals(-10f, restoredConn.mEnd, 0.01f)

        assertNotNull(loaded.assignmentKit)
        assertEquals("Kit Praktikum DOL", loaded.assignmentKit?.name)
        assertEquals(4, loaded.assignmentKit?.allowedComponents?.size)

        // Pastikan deserialize tidak menimpa singleton global milik kanvas aktif
        assertEquals("Kit Kanvas Aktif", WorkspaceManager.currentAssignmentKit?.name)
        WorkspaceManager.currentAssignmentKit = null
    }

    @Test
    fun legacyTxtRoundTrip_preservesMultiDigitTagsAndSpecialChars() {
        val elements = listOf(
            NativeElement(
                id = 1,
                svgData = "sourceL1L2L3N",
                tag = "-L1L2L3N",
                comment = "Sumber @ Panel # Utama\nBaris 2",
                x = 180f,
                y = 60f
            ),
            NativeElement(
                id = 2,
                svgData = "coilFlasher",
                tag = "-KT12",
                comment = "Timer Kedip",
                x = 300f,
                y = 240f,
                presetTime = 2.5f,
                presetTimeOff = 1.5f
            )
        )
        val connectors = listOf(
            NativeConnector(1, 1, 0, 2, 0, mStart = 10f, mCenter = 20f, mEnd = 30f)
        )

        val base64Txt = WorkspaceManager.exportToLegacyTxt(elements, connectors, asBase64 = true)
        val parsed = WorkspaceManager.parseLegacyTxt(base64Txt)

        assertNotNull("Hasil parse .txt Base64 tidak boleh null", parsed)
        val parsedElems = parsed!!.first
        val parsedConns = parsed.second

        assertEquals(2, parsedElems.size)
        assertEquals(1, parsedConns.size)

        val pwr = parsedElems.first { it.id == 1 }
        assertEquals("Tag -L1L2L3N tidak boleh rusak menjadi -LLLN123", "-L1L2L3N", pwr.tag)
        assertFalse("Komentar tidak boleh mengandung @", pwr.comment.contains("@"))
        assertFalse("Komentar tidak boleh mengandung newline", pwr.comment.contains("\n"))

        val flasher = parsedElems.first { it.id == 2 }
        assertEquals("-KT12", flasher.tag)
        assertEquals(2.5f, flasher.presetTime, 0.01f)
        assertEquals("presetTimeOff harus ikut terimpor", 1.5f, flasher.presetTimeOff, 0.01f)
    }

    @Test
    fun parallelCoilsAndOpenContactorDeadBranch() {
        val engine = NativeSimulationEngine()

        // Dua koil bertag sama "-KA1": koil 1 aktif, koil 2 mati -> kontak NO "-KA1" harus tetap menutup!
        // Kontaktor "-KM9" terbuka dengan kawat buntu di sisi beban -> kawat buntu harus Potential.NONE
        val l1 = NativeElement(1, "sourceL1", "-L1", "", 60f, 60f)
        val n = NativeElement(2, "sourceN", "-N", "", 60f, 300f)
        val coil1 = NativeElement(3, "coil", "-KA1", "", 180f, 180f)
        val coil2 = NativeElement(4, "coil", "-KA1", "", 270f, 180f)
        val auxNo = NativeElement(5, "contactNO", "-KA1", "", 360f, 120f)
        val lamp = NativeElement(6, "lamp", "-HL1", "", 360f, 240f)
        val openKm = NativeElement(7, "contactor3p", "-KM9", "", 480f, 120f)
        val idleLamp = NativeElement(8, "lamp", "-HL2", "", 480f, 240f)

        val elements = listOf(l1, n, coil1, coil2, auxNo, lamp, openKm, idleLamp)
        val deadStubWire = NativeConnector(7, 7, 1, 8, 0)
        val connectors = listOf(
            // Coil 1 diberi tegangan L1-N; Coil 2 tidak terhubung
            NativeConnector(1, 1, 0, 3, 0),
            NativeConnector(2, 3, 1, 2, 0),
            // Cabang lampu melalui kontak NO -KA1
            NativeConnector(3, 1, 0, 5, 0),
            NativeConnector(4, 5, 1, 6, 0),
            NativeConnector(5, 6, 1, 2, 0),
            // Kontaktor -KM9 terbuka (L1 di pin 0, kawat buntu di pin 1 ke lampu mati)
            NativeConnector(6, 1, 0, 7, 0),
            deadStubWire
        )

        val res = engine.step(elements, connectors, 16L)
        assertEquals("Koil 1 aktif harus menyalakan lampu lewat kontak -KA1 walau Koil 2 mati", 1, res.elementFrames[lamp.id])
        assertEquals("Kawat buntu pada kontaktor terbuka harus berpotensial NONE", Potential.NONE, res.wirePotentials[deadStubWire.id])
        assertFalse("Kawat buntu kontaktor terbuka tidak boleh mengalirkan arus", res.flowingConnectors.contains(deadStubWire.id))
    }
}
