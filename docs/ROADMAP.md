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
| Shell | Önce hazır, bağımsız parçalar (panel, bildirim, kilit ekranı, portal); zamanla kendi parçalarımız onların yerini alıyor. |
| Ajan istemcileri | Her MCP istemcisi: Claude Code, Codex, Hermes, yerel modeller. |
| Ajanın alanı | Her ajanın kendi görünmez sanal ekranı ve kendi seat'i (imleç ve klavye odağı) var. Kullanıcı isterse önizlemeyi izliyor ya da o ekrana geçip kontrolü alıyor. |
| Kullanıcının pencereleri | Ajan ancak izinle giriyor. İzin ekranda soruluyor: bir kez, bu oturum, her zaman ya da reddet. "Her zaman" cevapları dosyaya yazılıyor. |
| Algılama | Pencere başına ekran görüntüsü ve AT-SPI erişilebilirlik ağacı birlikte. |
| Öncelik | Önce iç içe (mevcut oturumun içinde pencere olarak) çalışan compositor ve ajan API'si. Plasma'yı bırakmak sonraki aşamalarda. |
| Repo | Public, GPL-3.0-or-later (kwm ve niri'den uyarlanan kodla uyumlu). Commit ve push kwm'deki gibi sormadan. |
| Değişmeyenler | Config TOML ve hot reload, X11 için xwayland-satellite, animasyon baştan zorunlu, Nix flake ve NixOS modülü. |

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
- **Ajan ekranı:** her ajan için bir sanal (headless) çıkış. Varsayılan 1920×1080, ölçek 1. Kullanıcının ekranlarında görünmüyor, ama compositor onu gerçek bir ekran gibi çiziyor. Ajanın başlattığı programlar buraya açılıyor. Kullanıcı önizlemesini bir pencerede izleyebiliyor ya da kısayolla o ekranı kendi monitörüne alıp kontrolü devralabiliyor.
- **Ajan seat'i:** her ajanın ayrı imleci ve klavye odağı. Böylece kullanıcı kendi penceresinde yazarken ajan başka bir pencereye tıklayabiliyor, ikisi birbirinin odağını çalmıyor. (Uygulamaların ikinci seat'i ne kadar desteklediği Aşama 0'da ölçülüyor; desteklemeyenler için yedek yol 7. bölümde.)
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
- Cevaplar: bir kez, bu oturum, her zaman, reddet. "Her zaman" cevapları `~/.config/agentwm/permissions.toml` dosyasına ajan adı ve app_id ile yazılıyor; elle düzenlenebiliyor.
- Ajan kullanıcının bir penceresine dokunurken o pencerenin etrafında ajana özel renkli bir çerçeve ve köşede küçük bir gösterge çıkıyor.
- Tek tuşla durdurma (varsayılan `Mod+Escape`): bütün ajanların girdisi anında kesiliyor, bekleyen istekleri reddediliyor. Tekrar basınca devam ediyor.
- Ekran kilidi açıkken ve izin penceresi açıkken ajanların girdisi kapalı.

**Güvenlik sınırı (dürüst hali)**

Bu sistem asıl olarak ajanın yanlış ya da kandırılmış (prompt injection) davranmasına karşı koruyor: ajan ekranda gördüğü bir metin yüzünden kullanıcının bankacılık sekmesine gidemez, çünkü izin compositor'da ve ajanın erişemediği yerde. Ama aynı kullanıcı olarak çalışan kötü niyetli bir program zaten kullanıcının dosyalarına erişebiliyor; bu projenin hedefi o değil. Önlem olarak soket yalnızca kullanıcıya açık (`$XDG_RUNTIME_DIR`, 0700) ve her ajan bağlantısı kendi adıyla kayda geçiyor.

**Algılama**

Ekran görüntüsü her uygulamada çalışıyor ama tıklama yerini tahmin etmek gerekiyor. AT-SPI ise düğmeleri, metin alanlarını ve menüleri adlarıyla veriyor ve onlara doğrudan "bas" diyebiliyor. İkisi birlikte kullanılıyor:

- Ajanın başlattığı programlara erişilebilirliği açan ortam değişkenleri veriliyor (Qt için `QT_LINUX_ACCESSIBILITY_ALWAYS_ON`, Chromium ve Electron için `--force-renderer-accessibility` benzeri ayarlar; kesin liste Aşama 0'da).
- AT-SPI'deki uygulama, Wayland penceresiyle pid ve başlık üzerinden eşleştiriliyor. Wayland'de uygulamalar kendi ekran konumlarını bilmediği için AT-SPI koordinatları pencereye göre çevriliyor.
- AT-SPI ağacı olmayan ya da eksik olan uygulamalarda (oyunlar, bazı Electron uygulamaları) yalnızca ekran görüntüsü kalıyor.

### 3.4 Plasma'sız masaüstü

Plasma bırakılınca KWin'in yanında şunlar da gidiyor: panel, başlatıcı, bildirimler, kilit ekranı, ekran paylaşımı ve dosya seçici portalları, polkit şifre penceresi, ağ ve ses araçları, Sistem Ayarları. Başta bunlar hazır ve bağımsız araçlarla karşılanıyor; compositor'ın görevi bu araçların beklediği standart protokolleri sağlamak.

| İhtiyaç | Hazır araç (öneri, Aşama 0'da kesinleşir) | Compositor'da gereken |
|---|---|---|
| Panel ve görev çubuğu | Waybar | layer-shell (var), `wlr-foreign-toplevel-management`, çalışma alanı protokolü (`ext-workspace`) |
| Başlatıcı | fuzzel | layer-shell |
| Bildirimler | mako ya da swaync | layer-shell |
| Kilit ekranı ve boşta kalma | swaylock ya da hyprlock, swayidle | `ext-session-lock-v1`, `ext-idle-notify-v1`, idle-inhibit |
| Ekran görüntüsü ve paylaşımı | xdg-desktop-portal-wlr ya da -gnome, grim, slurp | `ext-image-copy-capture` / screencopy, PipeWire |
| Dosya seçici | xdg-desktop-portal-kde ya da -gtk | yok |
| Polkit | polkit-kde-agent | yok |
| Pano geçmişi | cliphist | `wlr-data-control` |
| Gece ışığı | wlsunset | `wlr-gamma-control` |
| Ekran ayarları | kanshi, wlr-randr | `wlr-output-management` |
| Oyunlar | Steam, Proton | pointer-constraints, relative-pointer, xwayland-satellite (kwm'den) |

Bu araçlar NixOS modülüyle ve Config reposuyla birlikte kuruluyor. Zamanla kendi parçalarımız bunların yerini alıyor (Aşama 7).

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

### Aşama 0: Hazırlık, taşıma hazırlığı ve araştırma

- Repo, Cargo workspace, Nix flake, CI, lisans, `AGENTS.md` (kwm'inkinden uyarlanmış).
- kwm'den taşınacak dosyaların listesi ve her birinden çıkacak KDE bağlantıları.
- Araştırma (`docs/research/`):
  1. **İkinci seat:** Qt 6, GTK 4, GTK 3, Firefox, Chromium/Electron, foot ve Xwayland uygulamaları ikinci bir seat'ten gelen fare ve klavyeyi kabul ediyor mu? Her biri küçük bir deneme compositor'ında ölçülüyor. Bu sonuç ajan girdisinin yolunu belirliyor.
  2. **AT-SPI:** hangi uygulamada nasıl açılıyor, Wayland penceresiyle nasıl eşleşiyor, koordinatlar hangi türde geliyor, eylemler (düğmeye basma, metin yazma) ne kadar güvenilir. Rust tarafı: `atspi` crate'i (zbus üzerinde; zbus kwm'de zaten kullanıldı).
  3. **MCP:** `rmcp` (resmi Rust SDK) mi, Kioku'daki gibi kendi küçük JSON-RPC çekirdeğimiz mi; resim içeriği boyut sınırları; istemcilerin bildirim ve uzun süren araç desteği.
  4. **Sanal ekran:** Smithay'de gerçek oturum (udev) açıkken ekranı olmayan bir çıkışı iGPU'da ekran dışı (offscreen) çizmek; kare hızı ve bellek maliyeti.
  5. **Hazır shell parçaları:** 3.4'teki tablonun kesinleşmesi; ekran paylaşımı için hangi portalın hangi protokolü istediği.

**Kabul:** `nix develop` ve `cargo test` çalışıyor, araştırma belgeleri yazılmış, plan bulgulara göre güncellenmiş.

**Zorluk:** düşük-orta. Asıl değer araştırma 1 ve 2'de; ikisi de ajan API'sinin tasarımını değiştirebilir.

### Aşama 1: Taşıma ve iç içe temel

- kwm'den taşınan crate'ler yeni adlarla, KDE kodu olmadan derleniyor; kwm'in testleri yeni repoda geçiyor.
- İç içe (winit) ve headless backend'ler, beş layout, kayan pencereler, kurallar, geri alma, animasyon, hot reload.
- Yeni: `floating` düzeni ve ekran başına dinamik çalışma alanları.

**Kabul:** iç içe agentwm'de Konsole, Kate ve Dolphin açılıyor; altı layout da deneniyor; çalışma alanları boşalınca kapanıyor, gerekince açılıyor.

**Zorluk:** orta. Kodun çoğu hazır; asıl iş çalışma alanı modelinin değişmesi, çünkü kwm'de alanlar bütün ekranlarda ortaktı.

### Aşama 2: Ajan API'si v1 (iç içe)

- `agentwm-mcp`: stdio MCP sunucusu, compositor soketine bağlanıyor. Claude Code'a `claude mcp add agentwm -- agentwm mcp --agent claude` ile ekleniyor.
- Ajan ekranı (sanal çıkış) ve ajan seat'i; ajanın başlattığı programlar ajanın ekranına açılıyor.
- 3.3'teki Görme (AT-SPI hariç), Yapma ve Bekleme araçları.
- Ajan ekranının önizleme penceresi ve kontrolü devralma kısayolu.
- İşlem kaydı ve tek tuşla durdurma.
- Ajan görev testlerinin ilk hali.

**Kabul:** Claude Code agentwm'e bağlanıyor. Kullanıcı kendi penceresinde yazmaya devam ederken ajan kendi ekranında Kate'i açıp bir metin yazıyor ve dosyaya kaydediyor, Dolphin'de klasör oluşturuyor. Kullanıcı önizlemeden izliyor, durdurma tuşu ajanı anında kesiyor.

**Zorluk:** orta-yüksek. Projede en çok yeni kodun yazıldığı aşama. Seat konusu araştırma 1'in sonucuna bağlı.

### Aşama 3: Algılama ve güvenilirlik

- AT-SPI köprüsü: `ui_tree`, `find_element`, `element_action`, `wait_for_element`.
- Ajanın başlattığı programlarda erişilebilirliğin kendiliğinden açılması.
- Ajan görev testleri genişliyor (Qt, GTK, Firefox, Electron uygulamaları); başarı oranı ölçülüyor ve araçlar buna göre iyileştiriliyor.

**Kabul:** görev testlerinde Qt ve GTK uygulamalarındaki görevlerin büyük çoğunluğu ajan tarafından başarıyla yapılıyor (hedef oran Aşama 0'dan sonra belirleniyor); ajan düğmelere koordinat tahmin etmeden basabiliyor.

**Zorluk:** yüksek. AT-SPI her uygulamada aynı kalitede değil ve Wayland'de pencereyle eşleştirmek uğraştırıcı.

### Aşama 4: İzinler ve kullanıcının pencereleri

- Compositor'ın çizdiği izin penceresi; "görme" ve "dokunma" izinleri; `permissions.toml`.
- Kullanıcının penceresine dokunan ajan için renkli çerçeve ve gösterge.
- `request_access` ve `hand_over` araçları.

**Kabul:** ajan Firefox penceresine girmek isteyince ekranda soru çıkıyor; reddedilince ne görüyor ne dokunabiliyor; "her zaman" seçilince dosyaya yazılıyor ve bir sonraki seferde sorulmuyor; ajan izin penceresine tıklayamıyor.

**Zorluk:** orta. Mantık basit; dikkat isteyen kısım girdinin hiçbir yoldan izin penceresine sızmaması.

### Aşama 5: Gerçek donanım ve Plasma'sız oturum (ilk günlük kullanım hedefi)

- kwm'den tty backend, multi-GPU, jestler, xwayland-satellite (Steam).
- Ajan ekranlarının gerçek oturumda iGPU'da ekran dışı çizilmesi.
- 3.4'teki protokoller ve hazır araçlar; SDDM'de "agentwm" oturumu, systemd servisi, NixOS modülü, Config reposuna ekleme.
- Plasma oturumu SDDM'de yedek olarak kalıyor; kaldırılması ayrı bir karar.

**Kabul:** "agentwm" oturumuyla giriş yapılıyor; panel, başlatıcı, bildirimler, kilit ekranı, ses ve ağ, ekran paylaşımı (tarayıcı, Discord) ve Steam çalışıyor; bir hafta boyunca günlük işler bu oturumla yapılabiliyor ve ajanlar aynı oturumda çalışıyor.

**Zorluk:** orta. Donanım kısmı kwm'de zaten yapıldı; yeni olan, Plasma'nın sağladığı her şeyin hazır araçlarla tek tek yerine konması.

### Aşama 6: Ajan özellikleri derinleşiyor

- Aynı anda birden fazla ajan, her biri kendi ekranı ve seat'iyle.
- Olay akışı: ajan pencere açılması, odak değişmesi, bildirim gibi olaylara abone olabiliyor.
- Masaüstü servisleri araç olarak: pano, bildirimleri okuma ve gönderme, dosya seçici.
- Ajan oturumlarının kaydı ve tekrar izlenmesi (kareler ve işlem günlüğü).
- Ajanları gösteren bir genel bakış: hangi ajan çalışıyor, ekranında ne var, neye izni var.

**Kabul:** iki ajan aynı anda farklı ekranlarda farklı işler yapıyor; kullanıcı genel bakıştan ikisini de izleyip birini durdurabiliyor; bir ajan oturumu sonradan baştan sona izlenebiliyor.

### Aşama 7: Kendi shell'imiz

- Panel, başlatıcı, bildirimler ve ekran üstü göstergeler (OSD) projenin kendi parçaları oluyor; durumlarını doğrudan ajan API'sine veriyorlar (ajan paneli görüntüden okumak zorunda kalmıyor).
- Hazır araçlar tek tek bunlarla değiştiriliyor. Nasıl yazılacakları (ayrı layer-shell programları mı, compositor'ın içinde mi, hangi arayüz kütüphanesi) bu aşamanın başında araştırılıyor.

### Aşama 8: Görsellik ve ileri özellikler

- Blur, gölge, köşe yuvarlama, odak kenarı; kullanıcının kendi animasyon shader'ları (kwm'deki karar).
- Genel bakış ve çalışma alanı ızgarası.
- VRR, doğrudan tarama ve oyun performansı; Smithay X11Wm ile dahili Xwayland.

### Aşama 9: Masaüstü ortamı ve yayın

- Ayarlar uygulaması (ekran, girdi, layout, kısayollar, ajanlar ve izinler), ağ, ses ve bluetooth arayüzleri, oturum geri yükleme.
- Kalıcı proje adı, belgeler, nixpkgs paketi.

## 6. Kapsam dışı (şimdilik)

- Plasma ya da GNOME ile uyumluluk (KDE uygulamalarının çalışması dışında).
- Ajanların ağ üzerinden, başka bir bilgisayardan bağlanması. MCP yalnızca bu makinedeki istemcilere açık.
- Kötü niyetli yerel programlara karşı koruma (3.3, güvenlik sınırı).

## 7. Riskler

| Risk | Etki | Önlem |
|---|---|---|
| Uygulamaların ikinci seat desteği eksik olabilir (özellikle tarayıcılar ve Electron). | Ajan, kullanıcının odağını bozmadan girdi gönderemeyebilir. | Aşama 0'da ölçülüyor. Yedek yol: ajanın ekranındaki pencereler kullanıcıya görünmediği için tek seat'te odak kısa süreliğine ajana geçiyor; kullanıcının penceresinde ise girdi yalnızca izinle ve görünür şekilde gönderiliyor. |
| AT-SPI kapsamı uygulamaya göre değişiyor; Wayland'de pencereyle eşleştirmek zor. | Bazı uygulamalarda ajan yalnızca görüntüye güvenebiliyor. | Ekran görüntüsü her zaman yedek; görev testleri hangi uygulamada neyin çalıştığını sayılarla gösteriyor. |
| Ajan ekranda gördüğü bir metinle kandırılabilir (prompt injection). | Ajan istenmeyen bir işlem yapabilir. | İzinler compositor'da ve ajanın erişemediği bir pencerede; görünür gösterge, durdurma tuşu ve işlem kaydı. |
| Sanal ekranlar GPU ve bellek kullanıyor. | Pil ömrü ve akıcılık düşebilir. | Ajan ekranı yalnızca içinde değişiklik olunca ya da ajan istediğinde çiziliyor; ajan yokken hiç yok. |
| Plasma'nın sağladığı küçük şeylerin eksikliği (sistem tepsisi, polkit, otomatik bağlama, dosya ilişkilendirme). | Günlük kullanımda beklenmedik eksikler çıkabilir. | Plasma oturumu yedek olarak kalıyor; eksikler Aşama 5'in denemesinde listeleniyor. |
| MCP ve istemciler hızla değişiyor. | Bir istemcide araçlar farklı davranabilir. | Kioku'daki gibi protokol sürümü pazarlığı; testler birden fazla istemciyle. |
| Kapsam çok büyük (pencere yöneticisinden masaüstü ortamına). | Proje kullanılabilir hale gelmeden yorabilir. | Her aşama tek başına işe yarıyor: Aşama 2'de ajanlar iç içe çalışıyor, Aşama 5'te Plasma bırakılabiliyor. Sonrası bunun üstüne ekleniyor. |

## 8. Çalışma düzeni

- Her aşama küçük, tek başına test edilebilen parçalara bölünüyor; her parçanın sonunda test ve gerekirse ekran görüntüsü var.
- Her parçanın elle deneme adımları hem `docs/DENEME.md`'ye hem sohbet cevabına yazılıyor.
- Kontroller geçince commit ve push sormadan yapılıyor; CI yalnızca biten aşamalarda (`stage-N` etiketi) çalışıyor.
- Kararlar, ilerleme ve öğrenilenler Kioku'daki proje sayfasına (`projects/agentwm`) yazılıyor.
