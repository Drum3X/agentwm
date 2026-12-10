# 00. kwm'den taşıma listesi

Kaynak: kwm `645c13d` (github.com/Drum3X/kwm, arşivlenmiş). Toplam yaklaşık 16.500 satır Rust.

## Taşınanlar (Aşama 0, 2026-12-10)

`kwm-layout`, `kwm-anim`, `kwm-config` ve `kwm-ipc` olduğu gibi kopyalanıp yeniden adlandırıldı (`agentwm-*`). Hiçbiri Wayland'e ya da KDE'ye bağlı değildi. 62 testin hepsi yeni repoda geçiyor. Değişenler yalnızca adlar (`KWM_SOCKET` → `AGENTWM_SOCKET`, `~/.config/kwm` → `~/.config/agentwm`) ve bir yorum satırı.

Bu crate'lerde Aşama 1'de değişecek olanlar:

| Yer | Neden |
|---|---|
| `agentwm-layout/src/workspaces.rs` | Çalışma alanları KDE sanal masaüstleri gibi bütün ekranlarda ortaktı. Ekran başına dinamik modele çevrilecek. |
| `agentwm-layout` | `floating` düzeni eklenecek (şimdi yalnızca layout'ların üstündeki kayan katman var). |
| `agentwm-config` | `[agents]` ve izin ayarları gelecek. `avoid_panels` kalıyor (Waybar gibi alan ayırmayan paneller için de işe yarıyor). |
| `agentwm-ipc` | Olay aboneliği ve ajan istekleri eklenecek. |

## Compositor (`kwm-compositor`): Aşama 1'de taşınacak

| Dosya | Satır | Karar |
|---|---|---|
| `backend/winit.rs`, `backend/headless.rs` | 270 | Olduğu gibi. |
| `backend/tty.rs` | 993 | Olduğu gibi (Aşama 5'te kullanılacak ama derlenmesi baştan doğru). |
| `backend/inhibit.rs` | 97 | Kalıyor: iç içe çalışırken dıştaki masaüstünün kısayollarını susturuyor, her masaüstünde işe yarıyor. Plasma'yı anan yorum genelleşecek. |
| `render.rs`, `anim.rs`, `snapshot.rs`, `cursor.rs`, `gestures.rs`, `outputs.rs`, `xkb.rs`, `notice.rs`, `spawn.rs`, `xwayland.rs`, `ipc.rs` | ~2.500 | Olduğu gibi. `cursor.rs` ve `xwayland.rs` niri'den uyarlanmıştı; kaynak notları korunacak. |
| `handlers.rs` | 397 | Kalıyor. `org_kde_kwin_server_decoration` da kalıyor: Plasma'ya ait değil, Qt uygulamaları pencere çerçevesini bu protokolle konuşuyor (sway da destekliyor). |
| `layers.rs` | 279 | Kalıyor; plasmashell'e özel roller (`shell_windows`) çıkıyor. |
| `input.rs` | 606 | Kalıyor; KGlobalAccel'e giden yol (Qt tuş kodları, `globalaccel`) çıkıyor. Kısayollar yalnızca config'teki bağlardan geliyor. |
| `state.rs`, `main.rs` | 1.288 | Kalıyor; `kde`, `wm`, `globalaccel`, `vd`, `shell_windows`, Plasma oturumu alanları ve `--plasma-session` seçeneği çıkıyor. |
| `kde.rs` | 371 | Taşınmıyor (plasmashell protokolleri). |
| `globalaccel.rs` ve `kwm-kde` crate'i | 1.930 | Taşınmıyor (KGlobalAccel DBus servisi). |
| `virtual_desktops.rs` | 272 | Taşınmıyor; yerine ileride standart `ext-workspace` protokolü. |
| `window_management.rs` | 361 | Taşınmıyor; yerine `ext-foreign-toplevel-list` ve `wlr-foreign-toplevel-management`. |
| `session.rs` | 311 | Taşınmıyor (KWin'in oturum DBus arayüzü). Düzgün kapanış (SIGTERM) kısmı `main.rs`'e alınacak. |
| `tests/headless.rs`, `bin/kwm-test-client.rs` | ~600 | Taşınıyor; uçtan uca testlerin temeli. |
| `scripts/run` | | Taşınıyor. `plasma-nested`, `plasmashell-nested.sh`, `startplasma-kwm`, `gen-qt-keys.pl` taşınmıyor. |

Sonuç: compositor'ın yaklaşık 4.500 satırı taşınmıyor, geri kalan yaklaşık 7.000 satır küçük temizliklerle geliyor.

## kwm'in zaten sağladığı protokoller

compositor, shm, dmabuf, xdg-shell, xdg-decoration, KDE server decoration, layer-shell, xdg-activation, data-device, primary-selection, viewporter, fractional-scale, cursor-shape, output ve xdg-output.

## Plasma'sız günlük kullanım için eklenecek protokoller

Smithay'in kullanılan sürümünde (`57e6972`) hazır modülü olanlar:

| Protokol | Ne için |
|---|---|
| `ext-session-lock-v1` | Kilit ekranı (swaylock, hyprlock) |
| `ext-idle-notify-v1`, `idle-inhibit` | Boşta kalınca kilitleme ve ekranı kapatma; video oynarken engelleme |
| `ext-image-copy-capture-v1`, `ext-image-capture-source-v1` | Ekran görüntüsü ve paylaşımı (grim, portal) |
| `ext-foreign-toplevel-list-v1` | Pencere listesi (panel ve başlatıcılar için, salt okunur) |
| `ext-data-control-v1`, `wlr-data-control` | Pano geçmişi (cliphist) |
| `pointer-constraints`, `relative-pointer`, `pointer-gestures` | Oyunlar ve touchpad jestlerini uygulamaya iletmek |
| `keyboard-shortcuts-inhibit` | Sanal makine ve uzak masaüstü programlarının kısayolları alması |
| `linux-drm-syncobj` | NVIDIA ve yeni Mesa'da açık senkronizasyon |
| `presentation-time`, `fifo`, `commit-timing` | Video ve oyunlarda kare zamanlaması |
| `text-input-v3`, `input-method-v2` | Giriş yöntemleri (ileride) |
| `virtual-keyboard`, `virtual-pointer` | Uzak masaüstü ve otomasyon araçları; ajanlar bunları değil, compositor'ın kendi yolunu kullanacak |
| `security-context-v1` | Flatpak gibi kum havuzlarındaki uygulamaların ayrıcalıklı protokollere erişememesi |
| `xdg-foreign`, `xdg-toplevel-icon`, `xdg-system-bell`, `single-pixel-buffer`, `alpha-modifier`, `content-type` | Portal diyalogları, simgeler ve küçük uyumluluk işleri |

Smithay'de olmayan, niri gibi `wayland-protocols-wlr` ile elle yazılacaklar:

| Protokol | Ne için |
|---|---|
| `wlr-foreign-toplevel-management` | Waybar görev çubuğundan pencere etkinleştirme ve kapatma |
| `wlr-output-management` | wlr-randr, kanshi ile ekran ayarı |
| `wlr-gamma-control` | Gece ışığı (wlsunset) |
| `wlr-screencopy` | `ext-image-copy-capture` bilmeyen eski araçlar (gerekirse) |
| `ext-workspace-v1` | Waybar'da çalışma alanları |
