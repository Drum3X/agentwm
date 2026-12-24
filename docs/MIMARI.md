# agentwm: bugünkü kodun yapısı

Bugün ne olduğunu anlatır, ne olacağını değil. Yeni kararlar [YENI-BASLANGIC.md](YENI-BASLANGIC.md)'de. Arayüz crate'leri (`gfx`, `text`, `ui`, `shell`) sıfırdan yazılacak.

## 1. Crate'ler

| Crate | İşi |
|---|---|
| `agentwm-layout` | Saf düzen motoru. Wayland'den bağımsız, yalnızca dikdörtgen hesaplıyor. |
| `agentwm-anim` | Yay fiziği ve geçişler; saat dışarıdan veriliyor. |
| `agentwm-config` | Config dosyası, şeması, canlı yükleme. |
| `agentwm-ipc` | `agentwm msg` soketi ve istek tipleri. |
| `agentwm-agent` | Ajan desteğinin saf kısımları: izin kuralları, oturumlar, işlem kaydı. |
| `agentwm-mcp` | `agentwm mcp`: MCP istemcisiyle stdio üzerinden konuşan köprü ve AT-SPI. |
| `agentwm-gfx` | Ortak çizim çekirdeği: cam gölgelendiricisi, yaylar, tasarım sayıları (`design.rs`) ve renkler (`theme.rs`). |
| `agentwm-text` | Yazı tipi bulma, şekillendirme, satır kırma, çizim. |
| `agentwm-ui` | Arayüz kütüphanesi. Shell de compositor'ın kendi arayüzü de yalnız buradaki bileşenlerden kuruluyor. |
| `agentwm-protocols` | `agentwm-glass-v1` Wayland protokolü. |
| `agentwm-shell` | Shell programı ve bileşen galerisi (`--gallery`). |
| `agentwm-compositor` | `agentwm` programı (Smithay): donanım, çizim, girdi, protokoller, ajan ekranları. |

## 2. Ajan API'si

**Kavramlar**

- **Ajan oturumu:** bir MCP bağlantısı bir ajan demek. Ajanın bir adı var (`claude`, `codex`, ...); izinler ve kayıtlar bu ada bağlı.
- **Ajan ekranı:** her ajan için bir sanal (headless) çıkış. Boyutu varsayılan olarak 1280×800, ölçek 1; config'te `[agents] screen` ile değişiyor. Aşama 2'de görev testleriyle seçildi: 1920×1080 ile başarı aynı, ama ekran görüntüsü küçültülüp koordinatlar çevrildiği için 1280×800 daha basit ([research/03](research/03-mcp.md)). Kullanıcının ekranlarında görünmüyor ve yalnızca o ajanın başlattığı programlar bu çıkışı görüyor; Waybar gibi programlar oraya panel koymuyor. Compositor onu yalnızca ekran görüntüsü ya da önizleme istendiğinde çiziyor ([research/04](research/04-sanal-ekran.md)). Kullanıcı önizlemesini bir pencerede izleyebiliyor ya da kısayolla o ekranı kendi monitörüne alıp kontrolü devralabiliyor.
- **Ajan seat'i:** her ajanın ayrı imleci ve klavye odağı. Böylece kullanıcı kendi penceresinde yazarken ajan başka bir pencereye tıklayabiliyor, ikisi birbirinin odağını çalmıyor. (Aşama 1.5'te ölçüldü: Qt, GTK, Firefox, foot ve X11 ikinci seat'i kullanıyor, Chrome ve Electron Wayland'de kullanmıyor. Ajan seat'leri bu yüzden compositor açılırken açılıyor ve ajanın başlattığı programlar yalnızca o ajanın seat'ini görüyor; ayrıntı [research/01](research/01-ikinci-seat.md). Desteklemeyen pencereler için yedek yol 6. bölümde.)
- **İzin:** ajan kendi ekranında her şeyi yapabiliyor. Kendi ekranı dışındaki pencereler için "görme" ve "dokunma" ayrı izinler.
- **Kayıt:** ajanın yaptığı her işlem (araç, hedef pencere, sonuç, zaman) bir günlüğe yazılıyor.

**MCP araçları (ilk taslak)**

| Grup | Araçlar |
|---|---|
| Görme | `list_windows` (kimlik, başlık, app_id, pid, ekran, çalışma alanı, konum, odak), `list_outputs`, `list_workspaces`, `screenshot` (pencere ya da ekran, isteğe bağlı küçültme), `ui_tree` (pencerenin AT-SPI ağacı), `find_element` (ada, role ya da metne göre öğe arama) |
| Yapma | `launch` (programı ajanın ekranında başlatma), `click`, `double_click`, `drag`, `scroll`, `move_pointer`, `key` (`ctrl+s` gibi), `type_text` (Türkçe karakterler dahil), `element_action` (AT-SPI ile düğmeye basma, metin yazma), `focus`, `close`, `wm_action` (config'teki her eylem: layout değiştirme, taşıma, çalışma alanı) |
| Bekleme | `wait_for_window` (app_id ya da başlığa göre), `wait_for_idle` (pencere bir süre yeni kare çizmeyince), `wait_for_element` |
| Kullanıcıyla | `request_access` (kullanıcının bir penceresine izin isteme), `notify_user`, `hand_over` (kullanıcıdan bir adımı kendisinin yapmasını isteme, örneğin şifre girmek) |

Koordinatlar her zaman pencereye göre ve mantıksal piksel cinsinden; ekran görüntüsü küçültüldüyse oranı cevapta yazıyor. Ekran görüntüleri MCP'nin resim içeriği olarak dönüyor.

**İzin sistemi**

- İzin penceresini uygulama değil, compositor kendisi çiziyor ve yalnızca kullanıcının gerçek klavye ve faresinden girdi kabul ediyor. Ajanın girdisi bu pencereye hiçbir şekilde ulaşamıyor; ajan kendi iznini kendisi veremez.
- Cevaplar: bir kez, 10 dakika, bu oturum, her zaman, reddet. "Her zaman" cevapları `~/.config/agentwm/permissions.toml` dosyasına ajan adı ve app_id ile yazılıyor; elle düzenlenebiliyor.
- Ajan kullanıcının bir penceresine dokunurken o pencerenin etrafında ajana özel renkli bir çerçeve ve köşede küçük bir gösterge çıkıyor.
- Tek tuşla durdurma (varsayılan `Mod+Escape`): bütün ajanların girdisi anında kesiliyor, bekleyen istekleri reddediliyor. Tekrar basınca devam ediyor.
- Ekran kilidi açıkken ve izin penceresi açıkken ajanların girdisi kapalı.

**Güvenlik sınırı (dürüst hali)**

Bu sistem asıl olarak ajanın yanlış ya da kandırılmış (prompt injection) davranmasına karşı koruyor: ajan ekranda gördüğü bir metin yüzünden kullanıcının bankacılık sekmesine gidemez, çünkü izin compositor'da ve ajanın erişemediği yerde. Ama aynı kullanıcı olarak çalışan kötü niyetli bir program zaten kullanıcının dosyalarına erişebiliyor; bu projenin hedefi o değil. Önlem olarak soket yalnızca kullanıcıya açık (`$XDG_RUNTIME_DIR`, 0700) ve her ajan bağlantısı kendi adıyla kayda geçiyor.

**Algılama**

Ekran görüntüsü her uygulamada çalışıyor ama tıklama yerini tahmin etmek gerekiyor. AT-SPI ise düğmeleri, metin alanlarını ve menüleri adlarıyla veriyor ve onlara doğrudan "bas" diyebiliyor. İkisi birlikte kullanılıyor ([research/02](research/02-at-spi.md); Aşama 0'da Chrome'daki bir düğmeye imleç oynatmadan basıldı):

- Ajanın oturumunda `org.a11y.Status.IsEnabled` açılıyor; ajanın başlattığı programlara `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1` ve `ACCESSIBILITY_ENABLED=1` veriliyor, Chromium ve Electron programlarına `--force-renderer-accessibility` ekleniyor.
- AT-SPI'deki uygulama, Wayland penceresiyle pid ve başlık üzerinden eşleştiriliyor. Koordinatlar her zaman pencereye göre (`WINDOW`) alınıyor; ekran koordinatları Wayland'de anlamsız.
- Ajana yalnızca görünen öğeler gönderiliyor. Adsız simge düğmeleri için ekran görüntüsü kullanılıyor.
- Yazı hep compositor'ın klavye yolundan gidiyor; AT-SPI bulma, odaklama ve basma için.
- AT-SPI ağacı olmayan ya da eksik olan uygulamalarda (oyunlar, bazı Electron uygulamaları) yalnızca ekran görüntüsü kalıyor.
- AT-SPI çağrıları compositor'da değil, `agentwm mcp` sürecinde yapılıyor: donmuş bir uygulama compositor'ı bekletmemeli.

## 3. Hedef donanım

Geliştirme ve test makinesi `nitro`, kwm ile aynı:

- Intel Raptor Lake iGPU (UHD) ve NVIDIA RTX 4050 Mobile. Render iGPU'da.
- Dahili ekran (eDP-1), DP ve HDMI-A-1 Intel kartında. HDMI-A-2 NVIDIA kartında, oraya bağlanan ekran için multi-GPU kopyalama gerekiyor.
- NixOS (unstable), Secure Boot açık. Sistem yapılandırması Config reposunda.
