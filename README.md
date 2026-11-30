<p align="center">
  <a href="https://mashimurelay.vercel.app">
    <img src="mashimurelay-web/src_dev/assets/logo_mashimurelay.png" alt="Logo Mashimurelay" width="150" />
  </a>
</p>

<h1 align="center">Mashimurelay</h1>

<p align="center">
  <strong>Ekosistem Simulator CAD Kontrol Relay Elektromekanikal &amp; Motor Listrik Industri Lintas Platform (IEC 60617 &amp; DIN 72552)</strong><br />
  Monorepo resmi Mashimurelay yang menyatukan versi Web PWA, Windows Desktop (Rust + Tauri v2), dan Android Native (Kotlin) berbasis <em>offline-first</em> dengan Discrete-Event Equipotential Graph Solver, 117 simbol vektor industri, serta server Hotspot Kelas 100% luring untuk pembelajaran SMK.
</p>

<p align="center">
  <a href="https://mashimurelay.vercel.app">
    <img src="https://img.shields.io/badge/WEB%20PWA-VERCEL%20LIVE-1e293b?style=for-the-badge&logo=vercel&logoColor=white&labelColor=334155" alt="Web PWA Vercel" />
  </a>
  <img src="https://img.shields.io/badge/DESKTOP-RUST%20%2B%20TAURI%20v2-1e293b?style=for-the-badge&logo=tauri&logoColor=white&labelColor=334155" alt="Windows Rust Tauri v2" />
  <img src="https://img.shields.io/badge/MOBILE-PURE%20KOTLIN%20NATIVE-1e293b?style=for-the-badge&logo=kotlin&logoColor=white&labelColor=334155" alt="Android Kotlin Native" />
  <img src="https://img.shields.io/badge/STANDAR-IEC%2060617%20%7C%20DIN%2072552-1e293b?style=for-the-badge&labelColor=334155" alt="IEC 60617 dan DIN 72552" />
  <img src="https://img.shields.io/badge/KOMPONEN-117%20SIMBOL-1e293b?style=for-the-badge&labelColor=334155" alt="117 Komponen" />
  <img src="https://img.shields.io/badge/MODE-100%25%20OFFLINE--FIRST-1e293b?style=for-the-badge&labelColor=334155" alt="Offline First" />
</p>

<p align="center">
  <a href="#pratinjau-antarmuka">Pratinjau</a> &bull;
  <a href="#ekosistem-monorepo">Ekosistem</a> &bull;
  <a href="#fitur-utama">Fitur Utama</a> &bull;
  <a href="#arsitektur--alur-kerja">Arsitektur</a> &bull;
  <a href="#instalasi-build--pengujian">Build &amp; Tes</a> &bull;
  <a href="#struktur-direktori">Struktur</a> &bull;
  <a href="#lisensi--hak-cipta">Lisensi</a>
</p>

---

## Pratinjau Antarmuka

<table>
  <tr>
    <td align="center" width="50%">
      <img src="mashimurelay-web/assets/screenshots/mashimurelay-workspace.png" alt="Pratinjau Mashimurelay Web PWA" width="100%" />
      <br />
      <sub><strong>Mashimurelay Web &amp; PWA</strong> — Ruang kerja CAD 60 FPS, 10 modul praktikum SMK, dan simulasi offline-first di peramban.</sub>
    </td>
    <td align="center" width="50%">
      <img src="mashimurelay-windows/assets/screenshots/mashimurelay-desktop.png" alt="Pratinjau Mashimurelay Windows Desktop" width="100%" />
      <br />
      <sub><strong>Mashimurelay Windows Desktop (Tauri v2)</strong> — Stasiun kerja guru dengan microserver Hotspot Kelas 100% Offline LAN.</sub>
    </td>
  </tr>
</table>

---

## Ekosistem Monorepo

Seluruh platform berbagi format berkas sirkuit universal (`.smrl` JSON dan `.txt` kompatibel Simurelay), paritas 1:1 laporan praktikum PDF A4 2 halaman, serta 10 modul praktikum terstandar:

| Direktori | Platform | Stack Teknologi | Peran & Distribusi |
| :--- | :--- | :--- | :--- |
| [`mashimurelay-web/`](./mashimurelay-web) | **Web & Offline PWA** | HTML5, CSS3, Vanilla JS, Service Worker, jsPDF | Simulator lintas peramban & sumber UI utama; di-deploy otomatis ke [Vercel](https://mashimurelay.vercel.app) |
| [`mashimurelay-windows/`](./mashimurelay-windows) | **Windows Desktop** | Rust, Tauri v2, WebView2, Win32/NSIS | Stasiun kerja instruktur (~35 MB RAM), asosiasi berkas `.smrl`/`.srelay`, & Hotspot LAN Guru (`.exe`) |
| [`mashimurelay-android/`](./mashimurelay-android) | **Android Native** | Kotlin Native, GPU `Canvas`, AndroidSVG, ZXing | Aplikasi perangkat siswa 60–120 FPS tanpa WebView, pemindai QR soal, & pengumpul tugas LAN (`.apk`) |

---

## Fitur Utama

### 1. Mesin Simulasi Kelistrikan (*Discrete-Event Equipotential Graph Solver*)
- **Propagasi Multi-Rail Bitmask:** Menghitung distribusi potensial `L1`, `L2`, `L3`, `N`, `PE`, `DC+`, dan `DC-` secara simultan melalui *Breadth-First Search* (BFS) dengan konvergensi titik tetap (*fixed-point iteration*) deterministik.
- **Akurasi Catu Daya & Proteksi Gangguan:** Mendukung suplai 1-fasa, 3-fasa, Power Supply AC/DC, dan Generator 3-fasa berkabel, lengkap dengan penolakan beban pada simpul korslet, peleburan sekring (*fuse*), *auto-trip* MCB/ELCB, serta *Test-Trip* pada *Thermal Overload Relay* (TOR).
- **117 Simbol Standar IEC 60617 & DIN 72552:** Meliputi sumber daya, proteksi, sakelar, tombol tekan, kontaktor, koil/timer (`TON`, `TOF`, `Flasher`, `Latch`), kontak bantu, motor 1-fasa/3-fasa/Star-Delta/Dahlander/DC, beban indikator/audio, serta komponen kelistrikan otomotif.

### 2. Perangkat Pedagogis & Produktivitas Vokasi SMK
- **10 Modul Praktikum & 11 Rangkaian Contoh:** Mencakup kompetensi Industri (TITL: *DOL Starter*, *On-Delay*, *Off-Delay*, *Thermal Overload*, proteksi hubung singkat) dan Otomotif (TKR: *Klakson Relay*, *Lampu Sein & Hazard*, *Lampu Kepala*, *Motor Starter Solenoid*, *Wiper Auto-Stop*, *Pengapian TCI*) beserta video simulasi luring.
- **Generator Laporan Praktikum PDF A4 (2 Halaman):** Menghasilkan skema rangkaian vektor berpenomoran pin IEC/DIN di halaman pertama, serta daftar komponen (*Bill of Materials*) dan kolom etiket **Nilai / Paraf Guru** di halaman kedua secara identik di PC dan Android.
- **Classroom Hotspot 100% Offline LAN:** Guru menjalankan server HTTP multi-thread internal Rust di laptop Windows untuk menyebarkan soal `.smrl`, jobsheet PDF, *AssignmentKit* pembatas komponen, dan modul guru via QR Code ke 30–40 HP Android siswa tanpa internet, dilengkapi **Mode Praktikum (Revisi)** dan **Mode Ujian (Kunci 1× Kirim)**.

---

## Arsitektur & Alur Kerja

```mermaid
flowchart LR
  SRC["mashimurelay-web/src_dev<br/>(Sumber Frontend Bersih)"] --> BUILD["scripts/build-secure.js<br/>(Terser Minify & Obfuscate)"]
  BUILD --> WEB["mashimurelay-web/public<br/>(Deploy Vercel PWA)"]
  BUILD --> WINDIST["mashimurelay-windows/dist<br/>(Bundle WebView2 Otomatis)"]
  WINDIST --> TAURI["mashimurelay-windows/src-tauri<br/>(Rust Core + Hotspot LAN Server)"]
  TAURI <-->|"100% Offline LAN (QR / HTTP)<br/>/task.smrl, /jobsheet.pdf, /submit"| ANDROID["mashimurelay-android<br/>(Kotlin Native GPU Canvas)"]
```

---

## Instalasi, Build & Pengujian

### 1. Web & PWA (`mashimurelay-web`)
Prasyarat: **Node.js 18+ LTS**.
```powershell
cd mashimurelay-web
npm install
node --test tests/core.test.js   # Menjalankan 5 unit test solver, persistensi, .txt, & build HTML
npm run build                    # Memproduksi public/ (Web) dan ../mashimurelay-windows/dist/ (Desktop)
```
Untuk pratinjau lokal via server HTTP multi-thread (`public/`):
```powershell
python serve.py
```

**Konfigurasi Deploy Vercel (Monorepo):**
- **Root Directory:** `mashimurelay-web`
- **Build Command:** `npm run build` *(terdaftar di `mashimurelay-web/vercel.json`)*
- **Output Directory:** `public` *(terdaftar di `mashimurelay-web/vercel.json`)*
- **Ignored Build Step:** `git diff HEAD^ HEAD --quiet -- .` *(Vercel hanya membangun ulang jika `mashimurelay-web/` berubah)*

### 2. Windows Desktop (`mashimurelay-windows`)
Prasyarat: **Windows 10/11 (64-bit)**, **Visual Studio C++ Build Tools (MSVC)**, **Rust Toolchain 1.90+**, dan **Node.js 18+ LTS**.
```powershell
cd mashimurelay-windows
npm install
npm run build                    # Otomatis menjalankan build Web (beforeBuildCommand) -> NSIS Installer .exe
```
Menjalankan 6 *unit test* backend Rust (parser HTTP terpecah, anti *path traversal*, kunci Mode Ujian, reset sesi, & deteksi IP offline):
```powershell
npm --prefix mashimurelay-web run build
cd mashimurelay-windows\src-tauri
cargo test
```

### 3. Android Native (`mashimurelay-android`)
Prasyarat: **Android Studio / JDK 17** dan **Android SDK 35** (`minSdk 24`, `targetSdk 35`).
```powershell
cd mashimurelay-android
.\gradlew testDebugUnitTest      # Menjalankan 6 unit test solver, round-trip .smrl/.txt, & AssignmentKit
.\gradlew assembleDebug          # Membangun paket APK Debug
```

---

## Struktur Direktori

```text
Mashimurelay/
├── .gitignore                   # Aturan pengabaian terpadu (node_modules, public, dist, target, build, apk/exe)
├── README.md                    # Dokumentasi utama monorepo lintas platform
├── mashimurelay-web/
│   ├── src_dev/                 # Kode sumber pengembangan (index.html, css/, js/, sw.js, assets/)
│   ├── scripts/build-secure.js  # Pipeline minifikasi & sinkronisasi ke public/ dan ../mashimurelay-windows/dist/
│   ├── tests/core.test.js       # Pengujian otomatis Node (node --test)
│   ├── serve.py                 # Server LAN lokal multi-thread (ThreadingHTTPServer)
│   ├── package.json
│   └── vercel.json              # Konfigurasi hosting produksi Vercel
├── mashimurelay-windows/
│   ├── src-tauri/src/lib.rs     # Inti Rust: file dialog, Firewall Windows, & server Hotspot Kelas + unit test
│   ├── src-tauri/nsis/hooks.nsh # Pemasangan otomatis whitelist Windows Firewall (Domain/Private/Public)
│   ├── src-tauri/tauri.conf.json# Konfigurasi Tauri v2 dengan beforeBuildCommand otomatis ke Web
│   ├── src-tauri/Cargo.toml     # Konfigurasi crate & profil rilis LTO/strip
│   └── package.json
└── mashimurelay-android/
    ├── app/build.gradle.kts     # Konfigurasi Gradle Kotlin Native (SDK 24–35) + JUnit
    ├── app/src/main/java/       # MainActivity & modul nativecad (Canvas, Solver, PDF, Workspace, Modules)
    ├── app/src/main/assets/     # Katalog komponen, 10 modul praktikum, video simulasi, & aset SVG
    └── app/src/test/java/       # Pengujian unit JVM (SimulationAndParserTest.kt)
```

---

## Lisensi & Hak Cipta

Hak Cipta (c) 2026 **Mashimurelay Engineering Project (Mash Maulana)**. Seluruh hak dilindungi undang-undang.

> **Keterangan Standar & Orisinalitas Aset:** Seluruh 117 simbol skematik kelistrikan mengacu pada standar internasional publik **IEC 60617 / DIN 72552** dan dihasilkan mandiri sebagai vektor SVG *clean-room*. Mesin simulasi *equipotential graph*, isolasi gangguan, proteksi *auto-trip*, *Classroom Hotspot*, *Teacher Lab Mode*, generator laporan PDF A4, dan sintesis audio interaktif merupakan implementasi rekayasa orisinal Mashimurelay.
