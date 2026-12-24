# agentwm: mimari ve kalıcı kararlar

Bugün geçerli olan yapı ve kararlar. Ne yapılacağı [ROADMAP.md](ROADMAP.md)'de, arayüz kuralları [TASARIM.md](TASARIM.md)'de, camın teknik ayrıntısı [LIQUIDGLASS.md](LIQUIDGLASS.md)'de.

> **Değişiyor (2026-12-24).** Proje artık shell'ine bağımlı bir masaüstü ortamı. Aşağıdaki "Masaüstü ortamı", "Kullanım şekli" ve "Değişmeyenler" (config) satırları geçerli değil. Bkz. [YENI-BASLANGIC.md](YENI-BASLANGIC.md) §2.1.

## 1. Kararlar

| Konu | Karar |
|---|---|
| kwm ile ilişki | Ayrı proje. kwm KDE'ye fazla bağlı olduğu için bırakıldı. Rust mimarisi devam ediyor: KDE'ye bağlı olmayan crate'ler gözden geçirilip temiz bir repoya kopyalanıyor, `kwm-kde` ve Plasma kodu alınmıyor. |
| Masaüstü ortamı | Hiçbirine bağlı değil. KDE uygulamaları (Konsole, Dolphin, Kate) kullanılmaya devam ediyor, Plasma'nın kendisi değil. |
| Layout'lar | `scrolling`, `strip`, `master`, `dwindle`, `monocle` (kwm'den) ve yeni olarak tam bir `floating` düzeni. Her çalışma alanının kendi düzeni var, anında değişiyor. |
| Çalışma alanları | Ekran başına ve dinamik (niri gibi): her ekranın kendi listesi, boşalan kapanıyor, gerekince yenisi açılıyor. |
| Shell | Bütün parçalar projenin kendi kodu ve tek tasarım dili. Hazır araçlardan kalanlar (swaync, hypridle, polkit ajanı) yerlerine kendi parçamız gelene kadar duruyor. |
| Ajan istemcileri | Her MCP istemcisi: Claude Code, Codex, Hermes, yerel modeller. |
| Ajanın alanı | Her ajanın kendi görünmez sanal ekranı ve kendi seat'i (imleç ve klavye odağı) var. Kullanıcı isterse önizlemeyi izliyor ya da o ekrana geçip kontrolü alıyor. |
| Kullanıcının pencereleri | Ajan ancak izinle giriyor. İzin ekranda soruluyor: bir kez, 10 dakika, bu oturum, her zaman ya da reddet. Verilen izinler listelenip geri alınabiliyor. "Her zaman" cevapları dosyaya yazılıyor. |
| Algılama | Pencere başına ekran görüntüsü ve AT-SPI erişilebilirlik ağacı birlikte. |
| Öncelik | Önce iç içe çalışan compositor ve ajan API'si (bitti), sonra Plasma'sız günlük oturum (bitti). 2026-12-12 kararı: görsellik en önemli kısım; agentwm'in görsel olarak diğer pencere yöneticilerinden üstün olması hedefleniyor. |
| Kullanım şekli | agentwm tek başına bir pencere yöneticisi olarak kullanılabilir (standart protokoller korunuyor, başka paneller çalışıyor); kendi shell'imizle birlikte de tam bir masaüstü ortamı. Shell ayrı bir bileşen. |
| Denemeler | Uzun deneme dönemleri (örneğin bir hafta günlük kullanım) yapılmıyor; kabul listeleri kısa, hatalar kullanırken düzeltiliyor (2026-12-12). |
| Repo | Public, GPL-3.0-or-later (kwm ve niri'den uyarlanan kodla uyumlu). Tek dal `main`; commit ve push sormadan. |
| Değişmeyenler | Config TOML ve hot reload, X11 için xwayland-satellite (dahili Xwayland Aşama 10'da performans karşılaştırmasıyla değerlendirilecek), animasyon baştan zorunlu, Nix flake ve NixOS modülü. |

## 2. Crate'ler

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

## 3. Layout ve çalışma alanları

kwm'deki yapı korunuyor: her çalışma alanı layout'tan bağımsız bir pencere listesi (sıra, odak geçmişi) ve etkin layout'un kendi durumunu tutuyor. Layout değişince sıra ve odak korunuyor, eski layout'un durumu saklanıyor.

| Layout | Davranış | Referans |
|---|---|---|
| `scrolling` | Sonsuz yatay şerit, sütunlar | niri |
| `strip` | Sonsuz dikey şerit, satırlar | oz-wm |
| `master` | Ana alan ve yığın | dwm, Hyprland |
| `dwindle` | İkili ağaç, odaktaki alanı bölüyor | bspwm, Hyprland |
| `monocle` | Tek pencere tam alan | dwm |
| `floating` | Yeni. Serbest pencereler, sürükle-bırak, kenara ve köşeye yapıştırma, ilk açılışta akıllı yerleşim | Windows, KWin |

Diğer layout'larda kayan pencere katmanı kwm'deki gibi duruyor.

Çalışma alanları ekran başına ve dinamik: her ekranın kendi listesi var, listenin sonunda hep bir boş alan duruyor, boşalan alan kendiliğinden kapanıyor. Çalışma alanı başka bir ekrana taşınabiliyor. Ekran çıkarılınca çalışma alanları kalan ekrana geçiyor, ekran geri takılınca yerlerine dönüyor.

## 4. Ajan API'si

Projenin özü bu bölüm.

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

## 5. Hedef donanım

Geliştirme ve test makinesi `nitro`, kwm ile aynı:

- Intel Raptor Lake iGPU (UHD) ve NVIDIA RTX 4050 Mobile. Render iGPU'da.
- Dahili ekran (eDP-1), DP ve HDMI-A-1 Intel kartında. HDMI-A-2 NVIDIA kartında, oraya bağlanan ekran için multi-GPU kopyalama gerekiyor.
- NixOS (unstable), Secure Boot açık. Sistem yapılandırması Config reposunda.

## 6. Kapsam dışı ve riskler

- Plasma ya da GNOME ile uyumluluk (KDE uygulamalarının çalışması dışında).
- Ajanların ağ üzerinden, başka bir bilgisayardan bağlanması. MCP yalnızca bu makinedeki istemcilere açık.
- Kötü niyetli yerel programlara karşı koruma (4. bölüm, güvenlik sınırı).

### Riskler

| Risk | Etki | Önlem |
|---|---|---|
| Uygulamaların ikinci seat desteği eksik olabilir (özellikle tarayıcılar ve Electron). | Ajan, kullanıcının odağını bozmadan girdi gönderemeyebilir. | Aşama 1.5'te ölçüldü: tarayıcılardan yalnızca Chrome ve Electron (Wayland'de) ikinci seat'i kullanmıyor; ajanın kendi açtığı Chrome'a ajan seat'ini tek seat olarak göstermek bunu çözüyor ([research/01](research/01-ikinci-seat.md)). Kullanıcının kendi Chrome'u için yedek yol: ajanın ekranındaki pencereler kullanıcıya görünmediği için tek seat'te odak kısa süreliğine ajana geçiyor; kullanıcının penceresinde ise girdi yalnızca izinle ve görünür şekilde gönderiliyor. |
| AT-SPI kapsamı uygulamaya göre değişiyor; Wayland'de pencereyle eşleştirmek zor. | Bazı uygulamalarda ajan yalnızca görüntüye güvenebiliyor. | Ekran görüntüsü her zaman yedek; görev testleri hangi uygulamada neyin çalıştığını sayılarla gösteriyor. |
| Ajan ekranda gördüğü bir metinle kandırılabilir (prompt injection). | Ajan istenmeyen bir işlem yapabilir. | İzinler compositor'da ve ajanın erişemediği bir pencerede; görünür gösterge, durdurma tuşu ve işlem kaydı. |
| Sanal ekranlar GPU ve bellek kullanıyor. | Pil ömrü ve akıcılık düşebilir. | Ajan ekranı yalnızca içinde değişiklik olunca ya da ajan istediğinde çiziliyor; ajan yokken hiç yok. |
| Plasma'nın sağladığı küçük şeylerin eksikliği (sistem tepsisi, polkit, otomatik bağlama, dosya ilişkilendirme). | Günlük kullanımda beklenmedik eksikler çıkabilir. | Plasma kaldırıldı, yedek oturum GNOME; eksikler kullanırken bulunup düzeltiliyor, Aşama 7'de kendi shell'imiz kapatıyor. |
| MCP ve istemciler hızla değişiyor. | Bir istemcide araçlar farklı davranabilir. | Kioku'daki gibi protokol sürümü pazarlığı; testler birden fazla istemciyle. |
| Kapsam çok büyük (pencere yöneticisinden masaüstü ortamına). | Proje kullanılabilir hale gelmeden yorabilir. | Her aşama tek başına işe yarıyor: Aşama 2'de ajanlar iç içe çalışıyor, Aşama 5'te Plasma bırakılabiliyor. Sonrası bunun üstüne ekleniyor. |

