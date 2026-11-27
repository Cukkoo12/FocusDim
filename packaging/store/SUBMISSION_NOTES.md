# Microsoft Store Submission Guide — FocusDim

This guide summarizes everything prepared in this repository for publishing **FocusDim** to the Microsoft Store via **Partner Center** (`https://storedeveloper.microsoft.com`).

---

## 1. Reserve App Name & Get Identity (Partner Center)

1. Sign in at https://storedeveloper.microsoft.com with your Microsoft Partner Center account.
2. Go to **Apps and games** -> **New app** -> **MSIX or PWA app**.
3. Reserve the name **`FocusDim`**.
4. Open **Product management -> Product identity** and copy:
   - **`Package/Identity/Name`**
   - **`Package/Identity/Publisher`** (`CN=...`)
   - **`Package/Properties/PublisherDisplayName`**

---

## 2. Build Unsigned Store `.msix`

Run from the repository root (`D:\Ai\pc`) substituting your Partner Center values:

```powershell
.\packaging\msix\build_msix.ps1 `
    -IdentityName "<Package/Identity/Name>" `
    -Publisher "<CN=...>" `
    -PublisherDisplayName "<PublisherDisplayName>" `
    -Version "0.2.0.0"
```

Output: `dist\FocusDim-0.2.0.0-x64.msix` (**unsigned**, as required — Microsoft Store signs packages automatically during certification).

> Note: Microsoft Store requires the 4th version segment to stay `0` (e.g., `0.2.0.0`).

---

## 3. Store Listing Fields & Assets (Partner Center)

- **Category:** `Utilities & tools` -> `System utilities` (or `Productivity`)
- **Pricing & Availability:** Free (`$0`), All Markets
- **Privacy Policy URL:**  
  `https://github.com/Cukkoo12/FocusDim/blob/main/PRIVACY.md`
- **Website:**  
  `https://github.com/Cukkoo12/FocusDim`
- **Support Contact / URL:**  
  `https://github.com/Cukkoo12/FocusDim/issues`
- **License Terms:**  
  `https://github.com/Cukkoo12/FocusDim/blob/main/LICENSE`
- **Store Logo (300x300 PNG):**  
  Upload `packaging/store/StoreLogo_300x300.png`
- **Desktop Screenshot (1600x900 PNG, satisfies >= 1366x768 minimum):**  
  Upload `assets/preview.png`

---

### Listing Descriptions (Copy-Paste Ready)

#### English (`en-US`)
**Short description:**  
Ultra-lightweight utility that dims everything on your screen except your active window — ideal for focus, multi-monitor setups, and OLED displays.

**Description:**  
FocusDim is a fast, free, open-source Windows utility built in pure Rust + Win32. It keeps your active window 100% bright while gently dimming background windows, desktop clutter, and secondary monitors so you can stay focused without eye strain.

Key features:
- Shape-aware cutout that hugs Windows 11 rounded corners and custom window regions
- Native Windows 11 flyout matching your Light/Dark theme and system accent color
- Live opacity slider (5%–90%) with real-time preview via drag, scroll, or arrow keys
- Other Monitors Only mode: keep your entire active monitor bright and dim only secondary displays
- Pin Windows (`Ctrl + Alt + P`): keep up to 8 chosen windows (e.g., PiP video or reference docs) always bright
- Dim Taskbar toggle & global `Ctrl + Alt + D` pause/resume shortcut
- 100% offline with zero telemetry and ~0% idle CPU usage

#### Türkçe (`tr-TR`)
**Kısa açıklama:**  
Aktif pencereniz dışındaki tüm ekranı hafifçe karartan ultra hafif, ücretsiz ve açık kaynaklı odaklanma aracı.

**Açıklama:**  
FocusDim; saf Rust ve Win32 ile geliştirilmiş hızlı, ücretsiz ve %100 çevrimdışı çalışan bir Windows odaklanma yardımcısıdır. Çalıştığınız aktif pencereyi %100 parlak bırakırken arka plandaki pencereleri ve yan monitörleri göz yormadan karartır.

Özellikler:
- Windows 11 yuvarlatılmış köşelerini ve özel pencere şekillerini birebir takip eden akıllı kesim
- Windows Açık/Koyu teması ve sistem vurgu rengiyle uyumlu yerel açılır kontrol paneli
- Canlı önizlemeli %5–%90 karartma kaydırıcısı (sürükleme, fare tekerleği veya yön tuşları)
- Sadece Diğer Monitörler modu: aktif monitörü tamamen parlak bırakıp yalnızca pasif monitörleri karartma
- Pencere Sabitleme (`Ctrl + Alt + P`): 8 adede kadar seçili pencereyi (ör. PiP video veya referans doküman) her zaman parlak tutma
- Görev çubuğunu karartma seçeneği ve `Ctrl + Alt + D` anlık aç/kapa kısayolu

---

## 4. `runFullTrust` Justification & Notes for Certification

When Partner Center asks about the restricted capability **`runFullTrust`**:

> FocusDim is a classic Win32 desktop utility packaged via MSIX (`focusdim.exe`). It declares `runFullTrust` solely to install a standard `SetWinEventHook` listener for active window changes, read visible window bounds via `DwmGetWindowAttribute` / `GetWindowRgn`, and render a local click-through dim overlay (`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST`). It makes zero network requests (`internetClient` is not declared) and collects no user data.

### Notes for Certification (Testers)
> FocusDim launches quietly in the Windows System Tray (no main window opens at startup).
> 1. Click the FocusDim icon in the System Tray (bottom-right taskbar / overflow chevron) to open the opacity slider and toggles.
> 2. Click between any two windows to verify that only the active window stays bright while background windows dim.
> 3. Press `Ctrl + Alt + D` to pause/resume dimming, or `Ctrl + Alt + P` to pin/unpin a window so it stays bright.
