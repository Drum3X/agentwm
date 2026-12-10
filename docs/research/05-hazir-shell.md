# 05. Plasma'sız masaüstü için hazır parçalar

Soru: Aşama 5'te Plasma'yı bırakırken panel, bildirim, kilit ekranı ve portal gibi parçalar hangi hazır araçlarla karşılanır, bunlar compositor'dan hangi protokolleri bekler?

Sürümler nixpkgs-unstable'dan (2026-12-10). Protokol bilgileri programların kendi dosyalarından okundu.

| İhtiyaç | Araç (sürüm) | Compositor'dan beklediği | Smithay'de |
|---|---|---|---|
| Panel | Waybar 0.16.0 | layer-shell; çalışma alanları için `ext-workspace-v1`; görev çubuğu için `wlr-foreign-toplevel-management` | layer-shell var; diğer ikisi elle |
| Başlatıcı | fuzzel 1.15.0 | layer-shell | var |
| Bildirimler | mako 1.11.0 (sade) ya da SwayNotificationCenter 0.12.6 (bildirim geçmişi ve hızlı ayarlar paneli) | layer-shell | var |
| Kilit ekranı | swaylock 1.8.6 ya da hyprlock 0.9.7 | `ext-session-lock-v1` | var |
| Boşta kalma | swayidle 1.9.1 | `ext-idle-notify-v1` | var |
| Ekran görüntüsü | grim 1.5.0 + slurp 1.5.0 | `ext-image-copy-capture-v1` ve `ext-foreign-toplevel-list-v1` (eski `wlr-screencopy` de olur) | var |
| Ekran paylaşımı | xdg-desktop-portal-wlr 0.8.5 | `ext-image-copy-capture-v1`, `ext-foreign-toplevel-list-v1`, PipeWire | var |
| Dosya seçici | xdg-desktop-portal-kde 6.8.3 (KDE uygulamalarıyla aynı görünüm) ya da -gtk 1.15.3 | yok | |
| Polkit | polkit-kde-agent-1 6.8.3 | yok | |
| Pano geçmişi | cliphist 0.7.0 | `ext-data-control-v1` ya da `wlr-data-control` | var |
| Gece ışığı | wlsunset 0.4.0 | `wlr-gamma-control` | elle |
| Ekran ayarı | kanshi 1.9.0, wlr-randr 0.5.0 | `wlr-output-management` | elle |
| Ağ | nm-applet 1.36.0 | sistem tepsisi (Waybar'ın tray modülü, StatusNotifierItem) | yok |
| Ses | pwvucontrol 0.5.3 | yok | |

## Sonuçlar

- Ekran görüntüsü ve paylaşımı için eski `wlr-screencopy` gerekmiyor; grim ve xdg-desktop-portal-wlr yeni `ext-image-copy-capture` protokolünü biliyor ve Smithay'de hazır. Plan'daki "gerekirse wlr-screencopy" satırı düşüyor.
- Elle yazılacaklar dört protokol: `ext-workspace-v1`, `wlr-foreign-toplevel-management`, `wlr-gamma-control`, `wlr-output-management`. niri bunları `wayland-protocols-wlr` ile yazmış; referans olarak okunacak.
- Portallar: ekran paylaşımı için `wlr`, dosya seçici için `kde` portalı; hangisinin hangi arayüzü karşıladığı `portals.conf` ile belirleniyor. Bu dosya NixOS modülünde yazılacak.
- Bunların hepsi NixOS modülünde (`programs.agentwm`) isteğe bağlı paketler olarak toplanacak; Config reposu yalnızca modülü açacak.
- Kesin seçim (mako mı swaync mı, swaylock mı hyprlock mı) kullanıcının zevkine kalmış; Aşama 5'in başında kısa bir soruyla netleşecek.
