# Privacy Policy — FocusDim

**Effective Date:** 2026-11-28  
**Repository:** https://github.com/Cukkoo12/FocusDim  

**[English](#english) · [Türkçe](#türkçe)**

---

## English

FocusDim is an open-source, 100% offline Windows utility licensed under the MIT License.

### 1. Data Collection & Telemetry
- **Zero data collection:** FocusDim does **not** collect, store, transmit, track, or sell any personal data, usage analytics, telemetry, crash reports, window titles, screen contents, or screenshots.
- **No network connections:** FocusDim operates completely offline. It makes no outbound network requests and contains no ads, tracking SDKs, accounts, or license servers.

### 2. Local Settings & Screen Overlay
- **Window focus & bounds only:** FocusDim uses standard Windows APIs (`SetWinEventHook`, `GetForegroundWindow`, `DwmGetWindowAttribute`, `GetWindowRgn`) solely in memory on your device to determine which window is currently active and punch a bright cutout in the local dim overlay. No window text, keystrokes, or screen pixels are ever recorded or transmitted.
- **Local preferences:** Your settings (enabled state, dim opacity, `Other Monitors Only`, `Dim Taskbar`) are stored locally in Windows Registry under `HKEY_CURRENT_USER\Software\FocusDim`.

### 3. Contact
For privacy or security questions, please open an issue at:  
https://github.com/Cukkoo12/FocusDim/issues

---

## Türkçe

FocusDim, MIT Lisansı ile sunulan, açık kaynaklı ve %100 çevrimdışı çalışan bir Windows odaklanma aracıdır.

### 1. Veri Toplama ve Telemetri
- **Sıfır veri toplama:** FocusDim hiçbir kişisel veriyi, kullanım istatistiğini, telemetriyi, hata raporunu, pencere başlığını veya ekran içeriğini **toplamaz, saklamaz, iletmez ve paylaşmaz**.
- **Ağ bağlantısı yoktur:** Uygulama tamamen çevrimdışı çalışır. Dış sunuculara bağlantı kurmaz; reklam, izleme SDK’sı veya hesap sistemi içermez.

### 2. Yerel Ayarlar ve Ekran Katmanı
- **Yalnızca aktif pencere sınırları:** FocusDim, aktif pencereyi parlak bırakıp arka planı karartmak için yalnızca cihaz içi bellekte standart Windows API'lerini (`SetWinEventHook`, `GetForegroundWindow`, `DwmGetWindowAttribute`, `GetWindowRgn`) kullanır. Hiçbir pencere içeriği, tuş vuruşu veya ekran görüntüsü kaydedilmez.
- **Yerel tercihler:** Ayarlarınız (etkin durumu, karartma oranı, `Other Monitors Only`, `Dim Taskbar`) yalnızca yerel Windows Kayıt Defteri'nde (`HKEY_CURRENT_USER\Software\FocusDim`) saklanır.

### 3. İletişim
Gizlilik veya güvenlik soruları için GitHub üzerinden bildirim açabilirsiniz:  
https://github.com/Cukkoo12/FocusDim/issues
