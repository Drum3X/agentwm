# agentwm: yol haritası

`agentwm` geçici bir ad. Rust ve Smithay ile yazılan, hiçbir masaüstü ortamına bağlı olmayan bir Wayland compositor. İki şeyi birlikte hedefliyor:

1. **Kişisel bir tiling pencere yöneticisi:** kaydırmalı, dikey şerit, master-stack, dwindle, monocle ve floating düzenleri; ekran başına dinamik çalışma alanları; Plasma'nın yerini alacak günlük kullanım.
2. **Ajanların birinci sınıf kullanıcı olduğu bir masaüstü:** compositor'ın kendi MCP sunucusu var. Ajanlar pencereleri yapısal olarak görüyor, kendi ekranlarında ve kendi imleçleriyle çalışıyor, kullanıcının pencerelerine yalnızca izinle giriyor.

İleride bir masaüstü ortamına dönüşebilir. Temel ilke şu: **insanın yapabildiği her şeyi ajan da yapısal bir API ile yapabilmeli; ajanın yaptığı her şeyi insan görebilmeli ve durdurabilmeli.**

Kodu yapay zeka ajanları yazıyor. Kullanıcı koda dokunmuyor; kararları veriyor, her aşamanın sonunda sonucu deneyip onaylıyor. Her aşamanın otomatik testleri ve kullanıcının kendi elleriyle kontrol edeceği bir kabul listesi var.

## 1. Verilen kararlar (2026-12-10)

| Konu | Karar |
|---|---|
| kwm ile ilişki | Ayrı proje. kwm KDE'ye fazla bağlı olduğu için bırakıldı. Rust mimarisi devam ediyor: KDE'ye bağlı olmayan crate'ler gözden geçirilip temiz bir repoya kopyalanıyor, `kwm-kde` ve Plasma kodu alınmıyor. |
| Masaüstü ortamı | Hiçbirine bağlı değil. KDE uygulamaları (Konsole, Dolphin, Kate) kullanılmaya devam ediyor, Plasma'nın kendisi değil. |
| Layout'lar | `scrolling`, `strip`, `master`, `dwindle`, `monocle` (kwm'den) ve yeni olarak tam bir `floating` düzeni. Her çalışma alanının kendi düzeni var, anında değişiyor. |
| Çalışma alanları | Ekran başına ve dinamik (niri gibi): her ekranın kendi listesi, boşalan kapanıyor, gerekince yenisi açılıyor. |
| Shell | Şimdilik hazır, bağımsız parçalar (panel, bildirim, kilit ekranı, portal). 2026-12-12 kararı: en kısa zamanda hepsi projenin kendi kodu oluyor, tek tasarım diliyle (Aşama 7); Waybar, fuzzel gibi dış araçlar kalıcı olarak kullanılmayacak. |
| Ajan istemcileri | Her MCP istemcisi: Claude Code, Codex, Hermes, yerel modeller. |
| Ajanın alanı | Her ajanın kendi görünmez sanal ekranı ve kendi seat'i (imleç ve klavye odağı) var. Kullanıcı isterse önizlemeyi izliyor ya da o ekrana geçip kontrolü alıyor. |
| Kullanıcının pencereleri | Ajan ancak izinle giriyor. İzin ekranda soruluyor: bir kez, 10 dakika, bu oturum, her zaman ya da reddet. Verilen izinler listelenip geri alınabiliyor. "Her zaman" cevapları dosyaya yazılıyor. |
| Algılama | Pencere başına ekran görüntüsü ve AT-SPI erişilebilirlik ağacı birlikte. |
| Öncelik | Önce iç içe çalışan compositor ve ajan API'si (bitti), sonra Plasma'sız günlük oturum (bitti). 2026-12-12 kararı: görsellik en önemli kısım; agentwm'in görsel olarak diğer pencere yöneticilerinden üstün olması hedefleniyor. |
| Kullanım şekli | agentwm tek başına bir pencere yöneticisi olarak kullanılabilir (standart protokoller korunuyor, başka paneller çalışıyor); kendi shell'imizle birlikte de tam bir masaüstü ortamı. Shell ayrı bir bileşen. |
| Denemeler | Uzun deneme dönemleri (örneğin bir hafta günlük kullanım) yapılmıyor; kabul listeleri kısa, hatalar kullanırken düzeltiliyor (2026-12-12). |
| Repo | Public, GPL-3.0-or-later (kwm ve niri'den uyarlanan kodla uyumlu). Commit ve push kwm'deki gibi sormadan. |
| Değişmeyenler | Config TOML ve hot reload, X11 için xwayland-satellite (dahili Xwayland Aşama 10'da performans karşılaştırmasıyla değerlendirilecek), animasyon baştan zorunlu, Nix flake ve NixOS modülü. |

## 2. Hedef donanım

Geliştirme ve test makinesi `nitro`, kwm ile aynı:

- Intel Raptor Lake iGPU (UHD) ve NVIDIA RTX 4050 Mobile. Render iGPU'da.
- Dahili ekran (eDP-1), DP ve HDMI-A-1 Intel kartında. HDMI-A-2 NVIDIA kartında, oraya bağlanan ekran için multi-GPU kopyalama gerekiyor.
- NixOS (unstable), Secure Boot açık. Sistem yapılandırması Config reposunda.

## 3. Mimari

```
agentwm/
  crates/
    agentwm-layout/      Saf düzen motoru (kwm-layout'tan). Wayland'den bağımsız, yalnızca dikdörtgen hesaplıyor.
    agentwm-anim/        Yay fiziği ve geçişler (kwm-anim'den, değişmeden).
    agentwm-config/      Config dosyası, şeması, hot reload (kwm-config'ten, KDE kısımları çıkarılmış).
    agentwm-ipc/         `agentwm msg` soketi ve istek tipleri (kwm-ipc'ten; olay aboneliğiyle genişliyor).
    agentwm-agent/       Yeni. Ajan oturumları, izin kuralları, işlem kaydı, AT-SPI köprüsü. Smithay'den bağımsız kısımlar burada, testleri kolay.
    agentwm-mcp/         Yeni. `agentwm mcp`: MCP istemcisiyle stdio üzerinden konuşup compositor'ın soketine bağlanan köprü.
    agentwm-compositor/  `agentwm` programı (Smithay): backend'ler, render, girdi, protokoller, ajan ekranları ve seat'leri.
  docs/                  Plan, araştırmalar, deneme listeleri (Türkçe).
  nix/ ve flake.nix      Paket, NixOS modülü, geliştirme ortamı.
  tests/                 Headless uçtan uca testler ve ajan görev testleri.
```

### 3.1 kwm'den ne geliyor

| kwm parçası | Durum |
|---|---|
| `kwm-layout` (5 layout, workspace, kurallar, geri alma) | Taşınıyor. Global çalışma alanları ekran başına dinamik modele çevriliyor, `floating` düzeni ekleniyor. |
| `kwm-anim` | Olduğu gibi taşınıyor. |
| `kwm-config` | Taşınıyor; KDE'ye ait seçenekler çıkıyor, `[agents]` ve izin bölümleri ekleniyor. |
| `kwm-ipc` | Taşınıyor. Zaten pencere listesi, ekran görüntüsü, tuş ve fare isteklerini biliyor; ajan API'sinin altyapısı olacak. |
| Compositor: backend'ler (winit, tty, headless), render, girdi, imleç, jestler, çıkışlar, layer-shell, xwayland-satellite, kapanış animasyonu | Taşınıyor. |
| `kde.rs`, `globalaccel.rs`, `virtual_desktops.rs`, `window_management.rs`, Plasma oturum kodu, `kwm-kde` | Taşınmıyor. Global kısayollar config'teki kendi bağlarımızla, görev çubuğu desteği standart protokollerle (`ext-foreign-toplevel-list`, `wlr-foreign-toplevel-management`) geliyor. |

Kopyalanan her dosya ilk commit'te kaynağıyla (kwm commit'i, niri'den uyarlananlar için niri sürümü) belirtiliyor.

### 3.2 Layout ve çalışma alanları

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

### 3.3 Ajan API'si

Projenin özü bu bölüm.

**Kavramlar**

- **Ajan oturumu:** bir MCP bağlantısı bir ajan demek. Ajanın bir adı var (`claude`, `codex`, ...); izinler ve kayıtlar bu ada bağlı.
- **Ajan ekranı:** her ajan için bir sanal (headless) çıkış. Boyutu varsayılan olarak 1280×800, ölçek 1; config'te `[agents] screen` ile değişiyor. Aşama 2'de görev testleriyle seçildi: 1920×1080 ile başarı aynı, ama ekran görüntüsü küçültülüp koordinatlar çevrildiği için 1280×800 daha basit ([research/03](../research/03-mcp.md)). Kullanıcının ekranlarında görünmüyor ve yalnızca o ajanın başlattığı programlar bu çıkışı görüyor; Waybar gibi programlar oraya panel koymuyor. Compositor onu yalnızca ekran görüntüsü ya da önizleme istendiğinde çiziyor ([research/04](../research/04-sanal-ekran.md)). Kullanıcı önizlemesini bir pencerede izleyebiliyor ya da kısayolla o ekranı kendi monitörüne alıp kontrolü devralabiliyor.
- **Ajan seat'i:** her ajanın ayrı imleci ve klavye odağı. Böylece kullanıcı kendi penceresinde yazarken ajan başka bir pencereye tıklayabiliyor, ikisi birbirinin odağını çalmıyor. (Aşama 1.5'te ölçüldü: Qt, GTK, Firefox, foot ve X11 ikinci seat'i kullanıyor, Chrome ve Electron Wayland'de kullanmıyor. Ajan seat'leri bu yüzden compositor açılırken açılıyor ve ajanın başlattığı programlar yalnızca o ajanın seat'ini görüyor; ayrıntı [research/01](../research/01-ikinci-seat.md). Desteklemeyen pencereler için yedek yol 7. bölümde.)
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

Ekran görüntüsü her uygulamada çalışıyor ama tıklama yerini tahmin etmek gerekiyor. AT-SPI ise düğmeleri, metin alanlarını ve menüleri adlarıyla veriyor ve onlara doğrudan "bas" diyebiliyor. İkisi birlikte kullanılıyor ([research/02](../research/02-at-spi.md); Aşama 0'da Chrome'daki bir düğmeye imleç oynatmadan basıldı):

- Ajanın oturumunda `org.a11y.Status.IsEnabled` açılıyor; ajanın başlattığı programlara `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1` ve `ACCESSIBILITY_ENABLED=1` veriliyor, Chromium ve Electron programlarına `--force-renderer-accessibility` ekleniyor.
- AT-SPI'deki uygulama, Wayland penceresiyle pid ve başlık üzerinden eşleştiriliyor. Koordinatlar her zaman pencereye göre (`WINDOW`) alınıyor; ekran koordinatları Wayland'de anlamsız.
- Ajana yalnızca görünen öğeler gönderiliyor. Adsız simge düğmeleri için ekran görüntüsü kullanılıyor.
- Yazı hep compositor'ın klavye yolundan gidiyor; AT-SPI bulma, odaklama ve basma için.
- AT-SPI ağacı olmayan ya da eksik olan uygulamalarda (oyunlar, bazı Electron uygulamaları) yalnızca ekran görüntüsü kalıyor.
- AT-SPI çağrıları compositor'da değil, `agentwm mcp` sürecinde yapılıyor: donmuş bir uygulama compositor'ı bekletmemeli.

### 3.4 Plasma'sız masaüstü

Plasma bırakılınca KWin'in yanında şunlar da gidiyor: panel, başlatıcı, bildirimler, kilit ekranı, ekran paylaşımı ve dosya seçici portalları, polkit şifre penceresi, ağ ve ses araçları, Sistem Ayarları. Başta bunlar hazır ve bağımsız araçlarla karşılanıyor; compositor'ın görevi bu araçların beklediği standart protokolleri sağlamak. Ayrıntılar ve sürümler: [research/05](../research/05-hazir-shell.md).

| İhtiyaç | Hazır araç | Compositor'da gereken |
|---|---|---|
| Panel ve görev çubuğu | Waybar | layer-shell (var), `wlr-foreign-toplevel-management`, `ext-workspace-v1` |
| Başlatıcı | fuzzel | layer-shell |
| Bildirimler | mako ya da swaync | layer-shell |
| Kilit ekranı ve boşta kalma | swaylock ya da hyprlock, swayidle | `ext-session-lock-v1`, `ext-idle-notify-v1`, idle-inhibit |
| Ekran görüntüsü ve paylaşımı | grim, slurp, xdg-desktop-portal-wlr | `ext-image-copy-capture-v1`, `ext-foreign-toplevel-list-v1`, PipeWire |
| Dosya seçici | xdg-desktop-portal-kde | yok |
| Polkit | polkit-kde-agent | yok |
| Pano geçmişi | cliphist | `wlr-data-control` |
| Gece ışığı | wlsunset | `wlr-gamma-control` |
| Ekran ayarları | kanshi, wlr-randr | `wlr-output-management` |
| Oyunlar | Steam, Proton | pointer-constraints, relative-pointer, xwayland-satellite (kwm'den) |

Bu araçlar NixOS modülüyle ve Config reposuyla birlikte kuruluyor. Bunlar geçici: Aşama 7'de hepsinin yerini projenin kendi shell'i alıyor.

## 4. Test ve doğrulama

Kwm'deki kural aynen geçerli: hiçbir değişiklik "derleniyor" diye kabul edilmiyor.

- **Layout testleri:** birim ve özellik testleri (kwm'den geliyor). Yeni: `floating` ve ekran başına dinamik çalışma alanları için özellikler (boşalan alan kapanıyor, ekran çıkınca pencere kaybolmuyor).
- **Entegrasyon testleri:** compositor headless çalışıyor, gerçek istemciler açılıyor, IPC ile komut gönderilip durum ve ekran görüntüsü kontrol ediliyor (kwm'deki `headless.rs`).
- **MCP testleri:** test, `agentwm mcp`'ye gerçek bir MCP istemcisi gibi bağlanıyor; araçların listesi, şemaları, hata cevapları ve örnek akışlar (programı başlat, yaz, ekran görüntüsünü karşılaştır) kontrol ediliyor.
- **İzin testleri:** ajan girdisinin izin penceresine ulaşamadığı, reddedilen pencereye dokunamadığı, durdurma tuşunun her şeyi kestiği testlerle gösteriliyor.
- **Ajan görev testleri:** Kioku'daki uçtan uca teste benzer. Gerçek bir ajan (Claude Code, MCP üzerinden) headless compositor'da küçük, kontrol edilebilir görevler yapıyor: "Kate'te şu metni yazıp ~/test/a.txt olarak kaydet", "Dolphin'de klasör oluştur", "Konsole'da komut çalıştırıp çıktısını oku". Sonuç dosyadan ya da durumdan kontrol ediliyor, başarı oranı ve adım sayısı kaydediliyor. Ajan API'sindeki her değişiklik bu oranla ölçülüyor.
- **Kullanıcı kontrolü:** her aşama sonunda `docs/DENEME.md`'de kısa bir liste; kullanıcı onaylamadan sonraki aşamaya geçilmiyor.

## 5. Aşamalar

Süreler takvim tahmini değil. Her aşama, kabul listesi tamamlanınca bitmiş sayılıyor. Zorluk notları işin gerçek zorluğunu anlatıyor.

### Aşama 0: Hazırlık, taşıma hazırlığı ve araştırma (2026-12-10 tamamlandı ve onaylandı)

Sonuçlar: [docs/research/](../research/README.md). Repo: https://github.com/Drum3X/agentwm.

- Repo, Cargo workspace, Nix flake (geliştirme ortamı), CI, lisans, `AGENTS.md`. kwm'in saf crate'leri (`layout`, `anim`, `config`, `ipc`) taşındı, 62 testi geçiyor.
- kwm'den taşınacak compositor dosyalarının listesi ve çıkacak KDE bağlantıları ([research/00](../research/00-kwm-tasima.md)).
- Araştırma:
  1. **İkinci seat:** sway'deki deneme kurulum yüzünden geçersiz çıktı; ölçüm Aşama 1'in son parçasına taşındı ([research/01](../research/01-ikinci-seat.md)).
  2. **AT-SPI:** Qt 6, GTK 4 ve Chrome'da çalışıyor; Chrome'da bir düğmeye imleç oynatmadan basıldı ([research/02](../research/02-at-spi.md)).
  3. **MCP:** `rmcp` ile ayrı süreç ([research/03](../research/03-mcp.md)).
  4. **Sanal ekran:** kwm'in ekransız çıkışları ve ekran dışı çizimi temel; diğer programlardan gizleme gerekiyor ([research/04](../research/04-sanal-ekran.md)).
  5. **Hazır shell parçaları:** araçlar ve elle yazılacak dört protokol belli ([research/05](../research/05-hazir-shell.md)).

**Kabul:** `nix develop -c cargo test --workspace` çalışıyor, araştırma belgeleri yazılmış, plan bulgulara göre güncellenmiş.

### Aşama 1: Taşıma ve iç içe temel (2026-12-10 tamamlandı ve onaylandı)

Parçalar:

- 1.1 Compositor'ın taşınması ([research/00](../research/00-kwm-tasima.md)): iç içe (winit) ve ekransız backend'ler, beş layout, kayan pencereler, kurallar, geri alma, animasyon, hot reload, `agentwm msg`, uçtan uca testler. KDE kodu yok. Nix paketi ve `scripts/run`.
- 1.2 Ekran başına dinamik çalışma alanları.
- 1.3 `floating` düzeni; kayan pencereler ekran kenarına ve köşesine yapışıyor.
- 1.4 Pencere listesine pid (AT-SPI eşleştirmesi için).
- 1.5 İkinci seat ölçümü ([research/01](../research/01-ikinci-seat.md)): IPC ile ikinci bir seat açılıyor, Qt 6, GTK 4, GTK 3, Firefox, Chrome, bir Electron uygulaması, foot ve bir X11 uygulamasında tıklama, yazma ve birinci seat'in bozulup bozulmadığı ölçülüyor. Sonuç Aşama 2'de ajan girdisinin yolunu belirliyor. Sonuç: Qt 6, GTK 3-4, Firefox, foot ve X11 ikinci seat'ten tıklama ve Türkçe yazı alıyor, kullanıcının odağı bozulmuyor; Chrome ve Electron Wayland'de yalnızca ilk seat'i kullanıyor; GTK ve Firefox sonradan eklenen seat'i görmüyor; X11'de seat'ler tek odakta birleşiyor.

**Kabul:** iç içe agentwm'de Konsole, Kate ve Dolphin açılıyor; altı layout da deneniyor; çalışma alanları boşalınca kapanıyor, gerekince açılıyor; ikinci seat ölçümünün sonuçları yazılmış.

**Zorluk:** orta. Kodun çoğu hazır; asıl iş çalışma alanı modelinin değişmesi, çünkü kwm'de alanlar bütün ekranlarda ortaktı.

### Aşama 2: Ajan API'si v1 (iç içe)

- `agentwm-mcp`: stdio MCP sunucusu, compositor soketine bağlanıyor. Claude Code'a `claude mcp add agentwm -- agentwm mcp --agent claude` ile ekleniyor.
- Ajan ekranı (sanal çıkış) ve ajan seat'i; ajanın başlattığı programlar ajanın ekranına açılıyor. Seat yolu Aşama 1.5'in sonucu ([research/01](../research/01-ikinci-seat.md)): ajan seat'leri compositor açılırken açılıyor; ajanın başlattığı programlar (X11 için ajana ayrı bir xwayland-satellite) yalnızca o ajanın seat'ini görüyor; kullanıcının X11 programları ajan seat'ini görmüyor.
- 3.3'teki Görme (AT-SPI hariç), Yapma ve Bekleme araçları.
- Ajan ekranının önizleme penceresi ve kontrolü devralma kısayolu.
- İşlem kaydı ve tek tuşla durdurma.
- Ajan görev testlerinin ilk hali.
- Sonuç: 18 MCP aracı (`list_windows`, `screenshot`, `launch`, `click`, `type_text`, `wait_for_idle` ve diğerleri). Ajanın programlarının kendi DBus oturumu var (KDE programları açık kopyayı yeniden kullandığı için). Önizleme `Mod+A`, devralma `Mod+Shift+A`, durdurma `Mod+Escape`; devam ettirmeyi ve devralmayı bitirmeyi yalnızca kullanıcının klavyesi yapabiliyor. Görev testleri `scripts/agent-tasks` ile gerçek Claude Code'u yalıtılmış bir agentwm'de çalıştırıyor; sonuçlar `tests/agent-tasks/results.jsonl` dosyasında ([DENEME](DENEME-gecmis.md)). Testler ilk koşularda bir hata buldu (menüden açılan pencere ajanın yazısını almıyordu) ve düzeltildi; ajan ekranındaki programlar artık monocle düzeninde, ekranı doldurarak açılıyor. Seat'i yalnızca ajanın programlarına göstermek Smithay'de mümkün olmadığı için Smithay'in bir fork'u kullanılıyor (github.com/Drum3X/smithay, dal `agentwm`).

**Kabul:** Claude Code agentwm'e bağlanıyor. Kullanıcı kendi penceresinde yazmaya devam ederken ajan kendi ekranında Kate'i açıp bir metin yazıyor ve dosyaya kaydediyor, Dolphin'de klasör oluşturuyor. Kullanıcı önizlemeden izliyor, durdurma tuşu ajanı anında kesiyor.

**Zorluk:** orta-yüksek. Projede en çok yeni kodun yazıldığı aşama. Seat yolu Aşama 1.5'te belli oldu.

### Aşama 3: Algılama ve güvenilirlik

- AT-SPI köprüsü: `ui_tree`, `find_element`, `element_action`, `wait_for_element`.
- Ajanın başlattığı programlarda erişilebilirliğin kendiliğinden açılması.
- Ajan görev testleri genişliyor (Qt, GTK, Firefox, Electron uygulamaları); başarı oranı ölçülüyor ve araçlar buna göre iyileştiriliyor.

**Kabul:** görev testlerinde Qt ve GTK uygulamalarındaki görevlerin büyük çoğunluğu ajan tarafından başarıyla yapılıyor (hedef oran Aşama 2'deki ilk ölçümden sonra belirleniyor); ajan düğmelere koordinat tahmin etmeden basabiliyor.

**Zorluk:** yüksek. AT-SPI her uygulamada aynı kalitede değil ve Wayland'de pencereyle eşleştirmek uğraştırıcı.

**Durum (2026-12-11):** AT-SPI köprüsü ve erişilebilirliğin kendiliğinden açılması bitti (ayrıntılar `docs/research/02-at-spi.md` ve `docs/DENEME.md` › 3.1). Görev testlerine Kate menüsü (kate-sort), Chrome formu (chrome-form) ve GTK 4 düzenleyici (gtk-save) eklendi; ortam hatası dışındaki 16 koşunun 16'sı başarılı. Aşama 3 bitti, onay bekliyor (Firefox sistemde olmadığı için denenmedi).

### Aşama 4: İzinler ve kullanıcının pencereleri

- Kontrol soketinin ajanlara kapanması: ajanın programları ve MCP istemcisinin komutları sokete yalnızca kendi ajanları adına ulaşabiliyor (yapıldı, 4.1).
- Compositor'ın çizdiği izin penceresi; "görme" ve "dokunma" izinleri; `permissions.toml` (yapıldı, 4.2).
- Ajanın izinle kullanıcının masaüstünü yönetmesi: çalışma alanları, yerleşimler, pencere taşıma, odaklama, kapatma, program başlatma, masaüstü listesi ve ekran görüntüsü (`user_desktop`, `user_screenshot`, `user_action`, `user_window`, `user_launch`; yapıldı, 4.2). Kullanıcının isteğiyle eklendi (2026-12-11).
- Kullanıcının pencerelerine izinle girdi (tıklama, yazma, tuş, kaydırma) ve pencere görüntüsü, uygulama başına izinle (`user_input`, `user_screenshot` window ile; yapıldı, 4.3). Girdi kullanıcının imleci ve klavyesiyle gidiyor ama kısayolları çalıştırmıyor.
- Kullanıcının penceresine dokunan ajan için renkli çerçeve ve ajanın adını taşıyan etiket (yapıldı, 4.3).
- `hand_over`: ajan bir adımı kullanıcıya bırakıyor, kullanıcı Super+Enter ile bitti diyor (yapıldı, 4.3). Ayrı bir `request_access` aracına gerek kalmadı: `user_*` araçları gerekince kendileri soruyor.
- Kullanıcının pencerelerinin erişilebilirlik ağacı, uygulama başına izinle (`user_ui_tree`, `user_find_element`; `element_action` bu öğelerde dokunma izni istiyor; yapıldı, 4.4). agentwm kullanıcının oturumunda erişilebilirlik veri yolu yoksa kendisi başlatıyor; ayar yalnızca bellekte, dconf'a yazılmıyor. NixOS erişilebilirliği ortam değişkenleriyle kapattığı için agentwm'in başlattığı programlarda bu değişkenler kaldırılıyor. `[agents] user_accessibility = false` ile kapatılabiliyor.

**Kabul:** ajan Firefox penceresine girmek isteyince ekranda soru çıkıyor; reddedilince ne görüyor ne dokunabiliyor; "her zaman" seçilince dosyaya yazılıyor ve bir sonraki seferde sorulmuyor; ajan izin penceresine tıklayamıyor.

**Zorluk:** orta. Mantık basit; dikkat isteyen kısım girdinin hiçbir yoldan izin penceresine sızmaması.

### Aşama 5: Gerçek donanım ve Plasma'sız oturum (2026-12-12 tamamlandı ve onaylandı)

- kwm'den tty backend, multi-GPU, jestler, xwayland-satellite (Steam).
- Ajan ekranlarının gerçek oturumda iGPU'da ekran dışı çizilmesi.
- 3.4'teki protokoller ve hazır araçlar; SDDM'de "agentwm" oturumu, systemd servisi, NixOS modülü, Config reposuna ekleme.
- Durum: oyunlar için işaretçi kilidi ve pano yöneticileri (5.1), kilit ekranı ve boşta kalma (5.2), ekran görüntüsü ve paylaşımı (5.3), giriş ekranı oturumu, systemd birimi, portallar ve NixOS modülü (5.4), paneller için çalışma alanları ve görev çubuğu (5.5), ekran ayarı programları (5.6), gece ışığı (5.7) yapıldı. Ajan ekranları gerçek oturumda yalnızca gerektiğinde (önizleme, ekran görüntüsü) ana GPU'da çiziliyor; bu makinede ana GPU, dizüstü ekranını süren Intel iGPU, yani ajanlar NVIDIA'yı uyandırmıyor; kare zamanlaması zamanlayıcıyla, çizimsiz. Config reposuna eklendi ve günlük oturum olarak kullanılıyor.
- 2026-12-11'de gerçek oturumda kullanırken çıkanlar: ilk girişteki polkit ve hyprlock hataları düzeltildi (5.9); KDE Plasma kaldırıldı, yedek oturum GNOME oldu (5.10); kaydırırken takılma iki adımda giderildi ve çizim olay tabanlı oldu, niri ve anvil ile karşılaştırılarak (5.11–5.13); kullanılan düzenler ayardan seçiliyor, her işe tek kısayol (5.14); tam ekran (5.15); üç parmakla kaydırırken sıçrama (5.16); programlar ev klasöründe başlıyor, ekrandaki yazılar Türkçe, iki ajan aynı anda deneniyor (5.17); ekranı kapatma tuşu, ikinci GPU'ya bağlı ekranlar (HDMI) ve çalışma alanı değişirken pencerenin bir an boş görünmesi (5.18). Küçülemeyen pencereler düzenlerden taşmıyor, master yığını sütunlara bölünüyor (5.19). Kullanıcının isteğiyle Aşama 8'in görsellik işleri öne alındı: köşe yuvarlama, odak kenarı, gölge, temalar, saydamlık, duvar kağıdı ve bulanıklık, shader ile açılma ve kapanma efektleri (5.20).
- Eksik: HDMI gerçek bir monitörle denenmedi; kullanıcı monitörünün yanına gidince yakında kendisi deneyecek. Ajan ekranlarının iGPU'da ekran dışı çizimi zaten yapılmıştı. GTK açılır menülerinin erişilebilirlik konumları birkaç piksel kayık; ajanlar menülerde konum yerine element_action kullanıyor.
- Plasma kaldırıldı; yedek oturum GNOME.

**Kabul:** "agentwm" oturumuyla giriş yapılıyor; panel, başlatıcı, bildirimler, kilit ekranı, ses ve ağ, ekran paylaşımı (tarayıcı, Discord) ve Steam çalışıyor; günlük işler bu oturumla yapılabiliyor ve ajanlar aynı oturumda çalışıyor. Önceki "bir hafta günlük kullanım" şartı kullanıcının kararıyla kaldırıldı (2026-12-12): uzun deneme dönemleri yapılmıyor, hatalar kullanırken düzeltiliyor. Aşama 5 sırasında öne alınan işler: DENEME 5.19–5.28 (görünüm paketleri, ajan için değişen bölgeler ve ağaç farkı, izinleri görme ve geri alma, ayar dosyasına include, oturumu sonradan izleme, ekran paylaşımı göstergesi, Alt-Tab).

**Zorluk:** orta. Donanım kısmı kwm'de zaten yapıldı; yeni olan, Plasma'nın sağladığı her şeyin hazır araçlarla tek tek yerine konması.


**Plan değişikliği (2026-12-12, kullanıcının kararları):** uzun deneme dönemleri yapılmıyor; Aşama 5 kapandı. Metin olarak ajan genel bakışı kaldırıldı. Kendi shell'imize en kısa zamanda geçiliyor ve hiçbir dış shell aracı (Waybar, fuzzel ve benzerleri) kullanılmayacak. Görsellik projenin en önemli kısmı. Ajan yalıtımı isteğe bağlı bir ek olarak sona kaldı. Dahili Xwayland performans karşılaştırmasından sonra kararlaştırılacak.

### Aşama 6: Ajan özellikleri derinleşiyor

- Yapıldı: iki ajanın aynı anda çalışması (5.17), ajan oturumunu sonradan izleme (5.25), ajana yalnızca değişen ekran bölgelerini ve erişilebilirlik ağacının farkını verme (5.21, 5.23).
- **Olay akışı (yapıldı, 6.1):** MCP'de `events` aracı (bekleyebiliyor), IPC'de `agentwm msg events`; ajan yalnızca kendi ekranının olaylarını alıyor, bildirimler yalnızca kullanıcının aboneliklerine gidiyor.
- **Bildirim araçları (yapıldı, 6.2):** `send_notification` ve izinli `user_notifications`; agentwm bildirimleri oturum veriyolunda kendisi dinliyor.
- **Dosya seçici aracı (yapıldı, 6.3):** `choose_file` yolu programın kendi dosya penceresine yazıp onaylıyor. Kendi portal arka ucumuz yazılmadı: Qt ve KDE programları portalı çoğu zaman kullanmıyor, bu yol daha çok programda çalışıyor. Yalnızca GTK penceresiyle denendi.
- **Pano aracı (yapıldı, 6.4):** `clipboard` ajanın kendi panosu, `user_clipboard` kullanıcının panosu (okuma ve yazma ayrı izin). Gerçek koruma Aşama 9'daki yalıtımla geliyor; o zamana kadar bu izin kurallara uyan ajanlar için.
- Kaldırıldı: metin olarak ajan genel bakışı (5.27); kullanıcı gerek görmedi.

**Kabul:** ajan bir programın açılmasını olayla bekliyor; kullanıcıya bildirim gönderiyor ve izinle bildirimlerini okuyor; kendi programındaki kaydetme penceresine dosya yolunu araçla veriyor; kullanıcının panosundan izinle metin alıyor.

**Durum:** bitti ve onaylandı (`stage-6`).

### Aşama 7: Kendi shell'imiz ve cam motoru

Karar (2026-12-12, araştırma 07): agentwm kendi başına bir masaüstü ortamına dönüşüyor. Shell ayrı bir program; cam ve şekil malzemesini compositor çiziyor, içeriği shell kendi küçük arayüz kütüphanemizle çiziyor. Bağımlılıklar olabildiğince az.

- **İlke:** bütün parçalar projenin kendi kodu ve tek tasarım dili. Waybar, fuzzel, swaync, hyprlock, hypridle gibi dış araçlar kullanılmıyor. agentwm shell olmadan da tek başına pencere yöneticisi olarak kullanılabilir kalıyor.
- **Tasarım:** küçük adalar şeklinde arayüz parçaları; ortada Apple'ın Dynamic Island'ına benzeyen, içeriğe göre şekil değiştiren bir ada. Malzeme liquid glass: arkasındakini mercek gibi büken, kenarı parlayan cam (örnek: bilalgursen/liquid-glass, MIT). Açılan parçalar ekran kenarından ya da kendi adasından damla gibi ayrılıyor: aradaki boyun uzuyor ve kopuyor.
- **Neden compositor:** Wayland'de bir program arkasında ne olduğunu göremiyor; cam ve adalar arası damla birleşmesi ancak compositor'da yapılabiliyor.
- **Ortak çizim çekirdeği (`agentwm-gfx`):** şekiller uzaklık alanlarıyla (SDF) shader içinde çiziliyor; compositor ve shell aynı shader'ları ve aynı yay animasyonlarını (`agentwm-anim`) kullanıyor. wgpu, vello gibi büyük kütüphaneler yok; OpenGL ES.
- **Dışarıdan alınanlar:** wayland-client ve protokoller, xkbcommon, ince bir GL yükleyici, ttf-parser, rustybuzz, calloop, zbus, PipeWire, PAM, küçük resim çözücüleri. Yerleşim, bileşenler, metin düzeni ve düzenleme, simge çizimi, yazı tipi bulma bizim.

Alt adımlar, her biri ayrı denenip gösteriliyor:

- **7.1 Cam motoru:** ortak çizim çekirdeği; compositor'da cam ada (arkadaki gerçek görüntüyü büken), iki adanın damla gibi birleşip ayrılması, yay animasyonlarıyla. Compositor'ın kendi çizdikleri (Alt-Tab, izin soruları) de bu malzemeye geçiyor.
- **7.2 Shell protokolü:** shell'in compositor'a "şurada şu şekilde, şu gruba yapışabilen bir ada var, hedefi şu" dediği agentwm'e özel Wayland protokolü; şeffaf shell yüzeyi; şekil ve içerik animasyonlarının aynı saatle eşlenmesi.
- **7.3 Metin:** yazı tipi bulma ve okuma, şekillendirme (rustybuzz), harf atlası, satır kırma, emoji; ilk ada olarak saat.
- **7.4 Arayüz kütüphanesi:** yerleşim, bileşenler (düğme, kaydırıcı, anahtar, liste, takvim, metin kutusu), girdi ve metin girişi protokolü, ajan API'sine bileşen ağacı; çalışma alanları adası ve Dynamic Island.
- **7.5 Sistem bağlantıları ve diğer adalar:** medya (MPRIS), hızlı ayarlar (NetworkManager, BlueZ, ses), pil, bildirim sunucusu ve merkezi, takvim, başlatıcı, kilit ekranı (PAM) ve boşta kalma, OSD, polkit şifre penceresi, oturum menüsü. Her parça bitince Config'teki dış aracın yerini alıyor.

**Kabul:** Config'ten Waybar, fuzzel, swaync, hyprlock, hypridle ve polkit ajanı çıkarılıyor, yerlerini shell alıyor; cam, damla ve Dynamic Island videolarla gösterilip kullanıcı onaylıyor.

**Zorluk:** çok yüksek; projenin en uzun aşaması. En riskli parça cam motoru ve kare kare eşzamanlı şekil animasyonu, en uzun parçalar metin ve sistem bağlantıları.

### Aşama 8: Görsellik ve ileri özellikler

Projenin en önemli kısmı: agentwm'in görsel olarak diğer pencere yöneticilerinden (niri, Hyprland, KWin, GNOME) üstün olması hedefleniyor. Shell'le aynı tasarım dilini paylaşıyor; shell'den bağımsız işleri (genel bakış gibi) Aşama 7'nin arasında da yapılabilir.

- Yapıldı (öne alındı): köşe yuvarlama, odak kenarı, gölge, temalar, saydamlık, duvar kağıdı ve bulanıklık, shader ile açılma ve kapanma efektleri (5.20); niri'deki gibi Alt-Tab (5.28).
- **Genel bakış (overview), niri'deki gibi:** bütün çalışma alanları küçülmüş olarak görünüyor; aralarında geziliyor, pencereler sürüklenip başka çalışma alanına bırakılabiliyor.
- **Üç parmakla çalışma alanı değiştirme:** nasıl olacağı (yön, his, genel bakışla ilişkisi) zamanı gelince kullanıcıyla tartışılıp kararlaştırılıyor.
- Alt-Tab'a niri'deki animasyonlar ve önizlemelere yuvarlak köşeler.
- Canlı bulanıklık: yalnızca duvar kağıdını değil pencerelerin arkasını da bulanıklaştıran (niri 26.04 gibi), pil ve performans ölçülerek.
- Bütün animasyonların cilası: pencere açılıp kapanması, çalışma alanı geçişi, düzen değişimi, ekranlar arası taşıma.
- VRR, doğrudan tarama ve oyun performansı.

**Kabul:** genel bakış ve üç parmak hareketi çalışıyor; animasyonlar ve bulanıklık ekran kayıtlarıyla gösteriliyor ve kullanıcı onaylıyor; oyunlarda kare süresi ölçülüyor.

**Zorluk:** yüksek. Genel bakış niri'de en karmaşık parçalardan biri.

### Aşama 9: Ajan yalıtımı (isteğe bağlı)

- Kullanıcı kendisi kullanmayacak; isteyenler için bir seçenek, varsayılan olarak kapalı.
- Ajanı ayrı bir Unix hesabında ya da sandbox'ta (bubblewrap, systemd) çalıştırma; ajanın hangi klasörlere erişebileceği; pano izninin gerçek bir korumaya dönüşmesi; ajana verilen erişilebilirlik bağlantısının daraltılması ([research/06](../research/06-gozden-gecirme-ve-yenilikler.md), bilinen sınırlar).

**Kabul:** yalıtılmış bir ajan kullanıcının panosunu, dosyalarını ve masaüstünü izinsiz kullanamıyor; kabuk komutlarıyla da süreç ağacından kaçamıyor.

**Zorluk:** yüksek. Claude Code gibi istemcilerin nasıl başlatılacağı ve dosyalara nasıl erişeceği düşünülmeli.

### Aşama 10: Masaüstü ortamı ve yayın

- Ayarlar uygulaması (shell'in tasarım diliyle): ekran, girdi, düzen, kısayollar, tema, ajanlar ve izinler.
- Oturum geri yükleme.
- Dahili Xwayland (Smithay X11Wm): xwayland-satellite ile performans karşılaştırması yapılıyor, etkisine göre karar veriliyor.
- HDMI ve çoklu ekran gerçek monitörde deneniyor (kullanıcı yakında deneyecek; çıkan hatalar o zaman düzeltiliyor).
- Kalıcı proje adı, belgeler, nixpkgs paketi.

## 6. Kapsam dışı (şimdilik)

- Plasma ya da GNOME ile uyumluluk (KDE uygulamalarının çalışması dışında).
- Ajanların ağ üzerinden, başka bir bilgisayardan bağlanması. MCP yalnızca bu makinedeki istemcilere açık.
- Kötü niyetli yerel programlara karşı koruma (3.3, güvenlik sınırı).

## 7. Riskler

| Risk | Etki | Önlem |
|---|---|---|
| Uygulamaların ikinci seat desteği eksik olabilir (özellikle tarayıcılar ve Electron). | Ajan, kullanıcının odağını bozmadan girdi gönderemeyebilir. | Aşama 1.5'te ölçüldü: tarayıcılardan yalnızca Chrome ve Electron (Wayland'de) ikinci seat'i kullanmıyor; ajanın kendi açtığı Chrome'a ajan seat'ini tek seat olarak göstermek bunu çözüyor ([research/01](../research/01-ikinci-seat.md)). Kullanıcının kendi Chrome'u için yedek yol: ajanın ekranındaki pencereler kullanıcıya görünmediği için tek seat'te odak kısa süreliğine ajana geçiyor; kullanıcının penceresinde ise girdi yalnızca izinle ve görünür şekilde gönderiliyor. |
| AT-SPI kapsamı uygulamaya göre değişiyor; Wayland'de pencereyle eşleştirmek zor. | Bazı uygulamalarda ajan yalnızca görüntüye güvenebiliyor. | Ekran görüntüsü her zaman yedek; görev testleri hangi uygulamada neyin çalıştığını sayılarla gösteriyor. |
| Ajan ekranda gördüğü bir metinle kandırılabilir (prompt injection). | Ajan istenmeyen bir işlem yapabilir. | İzinler compositor'da ve ajanın erişemediği bir pencerede; görünür gösterge, durdurma tuşu ve işlem kaydı. |
| Sanal ekranlar GPU ve bellek kullanıyor. | Pil ömrü ve akıcılık düşebilir. | Ajan ekranı yalnızca içinde değişiklik olunca ya da ajan istediğinde çiziliyor; ajan yokken hiç yok. |
| Plasma'nın sağladığı küçük şeylerin eksikliği (sistem tepsisi, polkit, otomatik bağlama, dosya ilişkilendirme). | Günlük kullanımda beklenmedik eksikler çıkabilir. | Plasma kaldırıldı, yedek oturum GNOME; eksikler kullanırken bulunup düzeltiliyor, Aşama 7'de kendi shell'imiz kapatıyor. |
| MCP ve istemciler hızla değişiyor. | Bir istemcide araçlar farklı davranabilir. | Kioku'daki gibi protokol sürümü pazarlığı; testler birden fazla istemciyle. |
| Kapsam çok büyük (pencere yöneticisinden masaüstü ortamına). | Proje kullanılabilir hale gelmeden yorabilir. | Her aşama tek başına işe yarıyor: Aşama 2'de ajanlar iç içe çalışıyor, Aşama 5'te Plasma bırakılabiliyor. Sonrası bunun üstüne ekleniyor. |

## 8. Çalışma düzeni

- Her aşama küçük, tek başına test edilebilen parçalara bölünüyor; her parçanın sonunda test ve gerekirse ekran görüntüsü var.
- Her parçanın elle deneme adımları hem `docs/DENEME.md`'ye hem sohbet cevabına yazılıyor.
- Kontroller geçince commit ve push sormadan yapılıyor; CI yalnızca biten aşamalarda (`stage-N` etiketi) çalışıyor.
- Kararlar, ilerleme ve öğrenilenler Kioku'daki proje sayfasına (`projects/agentwm`) yazılıyor.
