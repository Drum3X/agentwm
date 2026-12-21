# Liquid Glass UI'ı taşıma planı

Karar (2026-12-13): Apple'ın Liquid Glass'ını baştan kopyalamaktan vazgeçildi. Onun yerine [Liquid Glass UI](https://liquidglass.onemorethink.dev/) projesindeki her şey agentwm'e taşınıyor: cam motoru, bütün arayüz parçaları ve hareketleri. Shell'in teması da bunun üzerine kuruluyor.

Bu plan `liquidglass` dalında. Kullanıcı onaylayınca iş bu dalda yürür, her biten adım denenip onaylandıkça `main`'e birleştirilir.

## 1. Kaynak

- Proje: [bilalgursen/liquid-glass](https://github.com/bilalgursen/liquid-glass), MIT lisanslı. Taşıma `ce60ac1` sürümünden (v3.4) yapılır. Taşınan her dosyanın başına kaynak depo ve sürüm yazılır (AGENTS.md kuralı), lisans metni repoya eklenir.
- Projenin "çekme" hareketi (basılı tutulan camın imleci izleyip uzaması) Glass HQ'nun [liquid-glass](https://github.com/Glass-HQ/liquid-glass) 0.0.2'sinden (MIT) alınmış. O da ayrıca anılır.
- Projenin tek kuralı: "Görünüş shader sabitlerinde ve yay değerlerinde yaşıyor, motoru değiştirmeyin." Biz de sabitleri ve yay değerlerini aynen alıyoruz; uyarlama yalnızca web'e özgü kısımlarda yapılıyor.

### Projede ne var

| Parça | Ne yapıyor | Boyut |
|---|---|---|
| `engine.ts` | Tek cam shader'ı (yaklaşık 730 satır GLSL), yaylar, bütün görünüm sabitleri (GLOW, MIRROR, LIGHT, SPRINGS, PULL, COHESION, BUD, GOOEY, MORPH, MENU), damlalar, birleşme | 181 KB |
| `controls/glass/*` | Slider, Switch, Checkbox'ın kendi küçük çizicisi: kırılma haritası, fizik, tema renkleri | 47 KB |
| `glass-layer.tsx`, `glass-lens.tsx`, `glass-popup.tsx`, `glass-gather.ts` | Camı sayfaya yerleştiren katman, sekmelerin merceği, açılan yüzeyler (menü, açılır liste, popover), birleşip ayrılan camlar | 230 KB |
| `dom-snapshot.ts` | Sayfanın camın arkasındaki görüntüsünü çıkarır | 48 KB |
| 20 bileşen | Button, Action Button, Tabs, Badge, Slide to Confirm, Card, Slider, Switch, Checkbox, Select, Button Group, Dropdown Menu, Popover, Menu, Search, Input, Dialog, Accordion, Toast, Date Reel; ayrıca Sweep (sayfa geçişi) ve sayaç | yaklaşık 700 KB |

### Bizdekinden farkı

- **Arkadaki görüntü.** Web'de tarayıcı sayfanın arkasını vermediği için proje sayfayı kendisi resme çeviriyor (`dom-snapshot.ts`). Bizde compositor ekranın gerçek görüntüsünü zaten kopyalıyor, o yüzden bu parça taşınmıyor. Bu bizim lehimize: camın arkasında her şey, başka programların pencereleri de gerçek hâliyle görünür.
- **Ölçü.** Projede her şey 120 birim yüksekliğindeki bir cama göre tasarlanmış ("design unit") ve boyuta göre ölçekleniyor. Bizim boyut kuralımız (kısa kenar / 40) bunun yerini alıyor.
- **Buzlama.** Proje buzlamayı görüntünün küçültülmüş kopyalarından (mipmap) okuyor. Bizde bu Smithay'in kendi çizicisinde mümkün olmadığı için yarıya küçültme zinciriyle yapılıyordu. Yeni motor kendi GL programını kullanacağı için mipmap'i doğrudan okuyabilir.
- **İçerik.** Projede camın içindeki yazı ve simgeler de camla birlikte bükülüyor (örneğin Badge'de harfler kenarda eğiliyor). Bunun için camın içeriği bir resim olarak shader'a veriliyor. Bizde bu, shell'in içeriğini compositor'a cam ile birlikte vermesi demek; shell protokolüyle (7.2) geliyor.

## 2. Mimari kararı

Projede her bileşen her karede camın şeklini hesaplıyor (nerede, ne büyüklükte, damla nerede, ne kadar parlıyor), motor da bunu çiziyor. Bunu agentwm'de şöyle bölüyoruz:

- **`agentwm-gfx` (ortak çekirdek):** shader, yaylar, bütün sabitler ve cam şeklinin tanımı (projedeki `GlassLens`'in Rust karşılığı). Saf Rust ve GLSL; Wayland ya da Smithay'e bağlı değil, birim testleriyle sınanıyor.
- **Compositor:** yalnızca çizer. Ekranın görüntüsünü kopyalar, mipmap'ini çıkarır, shader'ı kendi GL programıyla çalıştırır. Şekli kendisi hesaplamaz; şekil ya shell'den ya da compositor'ın kendi arayüzünden (Alt-Tab, bildirimler, izin soruları) gelir.
- **Shell ve arayüz kütüphanesi (7.4):** bileşenlerin davranışı ve hareketleri burada. Her kare için cam şeklini hesaplar ve kendi yüzeyiyle aynı anda (aynı `commit` ile) compositor'a gönderir. Böylece içerik ve cam hiç kaymadan birlikte hareket eder.
- **Compositor'ın kendi arayüzü** aynı kütüphaneyi kendi içinde kullanır; Alt-Tab, bildirimler ve izin soruları da bu bileşenlerle yeniden yapılır.

Bu karar yol haritasının 7.2'sini (shell protokolü) değiştiriyor: protokol "şurada bir ada var" demek yerine "bu yüzeyin bu karedeki camı şu" der. Mevcut ada modeli (compositor'da yaylarla hareket eden adalar) yeni motorla değiştirilir.

## 3. Aşamalar

Her adımın sonunda ajan, projenin canlı sitesindeki bileşenle bizimkini aynı arka plan üzerinde yan yana karşılaştırır (sitenin ekran görüntüleri yalnızca yerelde tutulur, repoya girmez). Kullanıcıya yalnızca gözle bakması gerekenler bırakılır.

### L1. Motorun çekirdeği

Durum (2026-12-13): yapıldı. Shader kitteki gibi (yalnızca üç okuma uyarlandı), kendi GL programıyla ve mipmap'li kopya ile çiziliyor; cam modeli (button, card), yaylar, sabitler ve birleşme (COHESION) taşındı. Adalar artık bu camla çiziliyor; cam arkasındaki rengin açık ya da koyu olmasına göre beyaz ya da siyah oluyor (kit sayfa rengine göre seçiyor). İmleç ışığı (rim ışığının imlece eğilmesi) da eklendi. Sitedeki Button (açık ve koyu sayfada) ve Card, aynı arka plan üzerinde yan yana karşılaştırıldı. Kalan küçük fark: kit arka planı kendi ressamıyla yeniden çizdiği için ince çizgiler renk ayrışmasında bizde biraz farklı görünüyor. Alt-Tab şeridi ve bildirimler L6'ya kadar eski camla çiziliyor.

- Shader'ı GLSL ES 3.0 olarak, kendi GL programımızla taşımak; Smithay'in doku shader'ı yerine camı kendi `draw` içinde çizmek. Ekran kopyasına mipmap.
- `GlassLens` şekil modelini (gövde, dört köşe yarıçapı, damlalar, blob, boyun, kenar, gölge, ışık, malzeme) Rust'a taşımak.
- Yaylar (`stepSpring`) ve bütün sabitler; TypeScript'teki değerlerle birebir aynı olduklarını gösteren testler.
- Birleşme (COHESION): yan yana camların aralarında köprü kurup tek gövde gibi davranması.
- Mevcut adalar ve `debug-glass` yeni motorla çalışacak şekilde değişir; eski Apple ayarları kalkar.
- **Kanıt:** Card ve Button'ın durağan hâli sitedekiyle yan yana; birim testleri.

### L2. Işık, basma ve çekme

Durum (2026-12-13): yapıldı. GlassLayer'ın üstüne gelince şişme ve basınca büyüme yayları, basılan noktada kalan basma ışığı (LIGHT), basınca yayılıp sönen parlama (GLOW) ve basılı tutulan imlecin camı birkaç piksel peşinden çekip esnetmesi (PULL) kitteki sayılarla taşındı (`agentwm-gfx` liquid/button.rs). Adalar compositor imleciyle bunlara tepki veriyor; tıklama yine alttaki pencereye gidiyor. Sitedeki Button ile durağan, üstüne gelinmiş ve basılı hâlleri aynı arka planda yan yana karşılaştırıldı.

- İmleç ışığı (LIGHT), basınca parlama (GLOW), kenarın çevreyi yansıtması (MIRROR), çekme (PULL).
- Projede bunlar fareyle çalışıyor; bizde compositor imleci ve tıklamayı biliyor. Shell yüzeyleri için bu bilgi protokolle gelir, compositor'ın kendi arayüzü doğrudan kullanır.
- **Kanıt:** Button'ın üzerine gelme, basma ve çekme videosu, sitedekiyle yan yana.

### L3. Kendi çizicisi olan kontroller

Durum (2026-12-13): yapıldı. Kontrollerin kendi shader'ı olduğu gibi alındı; Switch, Checkbox ve RangeSlider kitin renkleri, cam ayarları, yayları, sürükleme ve fiskesiyle taşındı (`agentwm-gfx` liquid/controls.rs). Compositor onları kendi GL programıyla çiziyor; şimdilik `agentwm msg debug-controls` ile denenebiliyor, shell'e L4'te bağlanacak. Sitedekiyle durağan, basılı ve geçiş hâlleri yan yana karşılaştırıldı.

- Slider, Switch, Checkbox: kırılma haritası, fizik, tema renkleri (`glassTokens`, açık ve koyu).
- **Kanıt:** üçünün durağan ve hareketli hâli sitedekiyle yan yana.

### L4. Shell protokolü (eski 7.2'nin yerine)

Durum (2026-12-13): yapıldı. `agentwm-glass-v1` protokolü (`crates/agentwm-protocols`): bir program yüzeyi için cam nesnesi alıyor, her karede merceklerini (kitin `Lens`'i, JSON) o karenin `commit`'iyle gönderiyor; agentwm camı yüzeyin hemen altına çiziyor, aynı yüzeyin yakın mercekleri birleşiyor, kenar ışığı imlece dönüyor. Basma, şişme, parlama ve çekme programın kendi `wl_pointer`'ından hesaplanıyor. Cam ayarlardan kapatılınca programa "düz çiz" deniyor; agentwm camsız derlenince global hiç yok. Ajanların programları globali görmüyor. Şimdilik layer-shell yüzeyleri için; pencerelere gerekirse sonra.

- Yüzeye bağlı cam durumu: şekil, malzeme, içerik dokusu. Yüzeyle aynı `commit`'te uygulanır.
- İmleç ve tıklama bilgisinin cama ulaşması; cam kapalıyken shell'e "düz çiz" denmesi.
- Agent girdisinin hiçbir izin yüzeyine ulaşmaması kuralı burada da test edilir.
- **Kanıt:** iç içe çalıştırmada küçük bir istemcinin cam düğmesi.

### L5. Bileşenler (7.4 ile birlikte)

Sıra (2026-12-13): bileşenler DOM yerleşimi, yazı ve simgelerle kurulu; bunlar olmadan yalnız camları taşınabilir. Bu yüzden L5 üç alt adımla başlıyor, sonra bileşen grupları geliyor:

- **L5a. Metin (7.3):** `agentwm-text` crate'i: yazı tipi bulma (önce sitenin yazı tipi Geist, yoksa sistemin sans-serif'i), rustybuzz ile şekillendirme, satır kırma, harf atlası ve harfleri bir katmana çizme. Saf Rust, birim testleriyle; testler dev shell'in verdiği yazı tiplerini kullanıyor. Durum (2026-12-13): yapıldı; sitedeki Switch etiketi aynı genişlikte ve yan yana neredeyse aynı çiziliyor. Harf atlası şimdilik işlemcide; GPU'ya yükleme L5b'de.
- **L5b. Shell programı ve arayüz kütüphanesinin temeli (7.4):** `agentwm-shell` programı layer-shell yüzeyi açıyor, içeriğini kendisi çiziyor, camını L4 protokolüyle gönderiyor; yerleşim (satır, sütun, boşluk, hizalama), odak ve klavye, imleç olayları. Durum (2026-12-13): temeli yapıldı. `agentwm-ui` (satır, sütun, metin ve cam düğümleri; ölçme, yerleştirme, camın imleçle hareketi) ve `agentwm-shell` (ilk ada: ekranın üstünde ortada saat). Cam programa açık mı koyu mu çıktığını `tone` olayıyla söylüyor, yazı ona göre beyaz ya da koyu. İçerik şimdilik işlemcide çiziliyor (shm); odak ve klavye bileşenlerle birlikte gelecek.
- **L5c ve sonrası:** aşağıdaki gruplar, her biri sitedekiyle yan yana.

Projedeki sırayla, her biri ayrı denenir. Her bileşen için davranış (klavye, odak) arayüz kütüphanesinden, görünüş ve hareket projeden gelir.

1. Button, Button Group, Badge, Card. Durum (2026-12-13): Button yapıldı (`agentwm-ui::button`: clear ve tinted malzeme, dört boy, kenar çizgisi); sitedeki "Every prop" örneğinin malzeme, tint ve boy satırları aynı arka planda yan yana neredeyse aynı, genişlikler yarım pikselin altında aynı. Card malzemesi var (L1'de karşılaştırıldı), içi yazı ve simgeyle sonra. Sonra Button Group (öğelerin imleç gelince kelimesini açması dahil) ve Badge (kayan yazısını camın altından büken) yapıldı; ikisi de sitedekiyle yan yana neredeyse aynı. Bunun için kitin simge seti (Hugeicons, MIT) ve camın yüzeyin içeriğinin üstünde durabilmesi (`Lens::over`) eklendi. Son olarak Card'ın içi yapıldı: arayüz kütüphanesine CSS satır kutusu (`Line`), saydamlık (`Dim`), renkli kutu (`Fill`), iki uca yayma (`Apart`, justify-between) ve taban çizgisine hizalama eklendi; kartın iki katmanlı gölgesi de çiziliyor. Sitedeki hava durumu ve takvim kartları aynı arka planda yan yana neredeyse aynı. Grup 1 bitti.
2. Tabs (seçimin mercek olarak kayması), Select, Dropdown Menu, Popover, Menu (camın açılıp menüye dönüşmesi) Durum (2026-12-14): Select, Dropdown Menu, Tabs, Popover (`opening: 'morph'`) ve Menu (`opening: 'grow'`) baştan yazılıp gerçek 144 Hz ekranda onaylandı. Grup 2 bitti.
3. Slider, Switch, Checkbox (L3'ün bileşen hâli) Durum (2026-12-14): `agentwm-glass-v1` protokolüne `add_control` eklendi, `agentwm-gfx::liquid::ControlSnapshot` ile GPU kontrol çizicisi `agentwm-ui` bileşenlerine (`switch`, `checkbox`, `slider`) ve `agentwm-shell --gallery controls`'e bağlandı; gerçek ekranda onaylandı. Grup 3 bitti.
4. Input, Search (damla olarak ayrılan katmanlar) Durum (2026-12-14): `agentwm-gfx::liquid::Field` (`BUD`, `DROPLET_GAP`, `FIELD_OPTICS`, `SEARCH` yükseklik yayı), `agentwm-ui::{Key, TextBuf, input, search}`, `agentwm-shell` `wl_keyboard` (`xkbcommon`, tuş tekrarı, Ctrl+A/Ctrl+Backspace/ok kısayolları) ve `--gallery input` / `--gallery search` eklendi; gerçek ekranda onaylandı. Grup 4 bitti.
5. Dialog, Accordion, Toast Durum (2026-12-14): `agentwm-gfx::liquid::{Lens::surface_pane, overlay}` (`DialogMotion`, `AccordionMotion`, `ToasterMotion`), `agentwm-ui::{dialog, accordion, toaster}` (`Icon::Bell`) ve `agentwm-shell --gallery dialog` / `--gallery accordion` / `--gallery toast` eklendi; tam gate geçti, kullanıcı gerçek ekranda onayladı (2026-12-18). Grup 5 bitti.
6. Action Button, Slide to Confirm, Date Reel Durum (2026-12-18): `agentwm-gfx::liquid::{action, slide, date_reel}`, `agentwm-ui` içinde `action_button`, `slide_to_confirm`, `date_reel` ve `agentwm-shell --gallery action` / `--gallery slide` / `--gallery date-reel` eklendi; kullanıcı gerçek ekranda onayladı (2026-12-18). Grup 6 bitti.
7. Sweep: sayfa geçişindeki renk dalgası. Bizde bütün ekranın geçişi (örneğin çalışma alanı değiştirme) için kullanılabilir. Durum (2026-12-18): kitin dalgası (Jakub Antalik'in Distortion Waves'i: zaman çizelgesi `agentwm-gfx::liquid::wave`, çizicinin shader'ı olduğu gibi) ve `sweepPage`'in düz dönüşü (`agentwm-gfx::liquid::sweep::Turn`: iş bitince eski sayfa alınır, sonra yeni sayfa, sonra dalga geçer) taşındı. `agentwm-glass-v1` protokolüne `set_sweep` eklendi: program her karede dalganın karesini gönderiyor; agentwm eski ve yeni sayfanın resmini ekrandan alıp bulanık kopyalarını bir kez yapıyor, eski sayfayı dalganın önünde kalan yere kesiyor ve dalgayı her şeyin üstüne çiziyor. `agentwm-shell --gallery sweep` sitedeki "nereden gelsin" demosunu gösteriyor. Kitin kendi dalga dosyaları tarayıcıda aynı iki resimle aynı anlarda çizdirilip yan yana kondu: beş yönün hepsinde fark piksel başına 1/255'in altında. Henüz çalışma alanı değiştirmeye ya da başka bir günlük işe bağlı değil; bu kullanıcının kararı. Kaydırıcının sayfayı önceden çektiği yol (`leanPage`, `pullPage`) taşınmadı; kitin iki Sweep demosu da onu kullanmıyor.
8. Sayaç (GlassCounter): değeri değişince her basamağı 0-9 tamburu üzerinde dönerek yeni rakama geçen sayı (Transitions.dev'in "Spinning counter"ı). Durum (2026-12-18): hareketin hesabı `agentwm-gfx::liquid::counter` (kitin `REEL` sayıları, Bézier'i, iniş dalgası ve dönen tamburun sürmesi olduğu gibi; dışarıdan verilen saatle), çizimi `agentwm-ui::counter` (basamak başına CSS'in kaydırma, büyütme, bulanıklık ve saydamlığı), `agentwm-shell --gallery counter` sitedeki ilk Tabs örneğini ("Distance this week", km) gösteriyor. Kitin kendi fonksiyonları node'da çalıştırılıp 144 Hz'de bizimkiyle hücre hücre aynı çıktı. Sitedeki demo başsız Chromium'da adım adım saatle, bizimki başsız agentwm'de aynı karelerde çekildi (Week'ten Year'a ve Day'e): kareler aynı anda aynı yerde, fark harflerin kenar yumuşatmasında (`target/karsilastirma/counter/`). Kitin Slider'ının `showValue` sayacı bizim Slider'da henüz yok. Bununla L5'in bütün parçaları bitti.

İçeriği bükülen bileşenler (Badge'in harfleri, Tabs'in merceği altındaki yazı) metin çizimi (7.3) geldikten sonra tamamlanır.

### L6. Compositor'ın kendi arayüzü ve tema

- Alt-Tab, bildirimler, izin soruları, ekran paylaşım etiketi bu bileşenlerle yeniden yapılır.
- Tema: projenin açık ve koyu renkleri (`glassTokens`), clear ve tinted malzeme, "hızlı" tempo seçeneği. Config'te `[theme]` bunlara bağlanır.
- **Kanıt:** her parçanın ekran görüntüsü.

Durum (2026-12-19), L6a: temel ve Alt-Tab yapıldı.

- **Temel (`own_ui.rs`):** compositor kendi arayüzünü shell'le aynı kütüphaneyle çiziyor. `agentwm-ui` düğümleri işlemcide bir tuvale boyanıyor ve compositor'ın tuttuğu bir resme (`MemoryRenderBuffer`) yazılıyor; cam (kitin `Lens`'i) protokolden geçmeden doğrudan compositor'ın kendi cam çizicisine gidiyor (`glass::own_elements`, kendi kopya yuvalarıyla). Bir parça yalnızca gösterdiği şey (düğüm, ölçek, açık/koyu ton) değişince yeniden boyanıyor ve yalnızca değişen satırlar yenileniyor; durgunken hiç boyama yok. Bütün parçalar tek `Ui`'yi (yazı tipleri, bileşen durumları) paylaşıyor. Bildirimler, izin soruları ve paylaşım etiketi sonraki adımlarda bunu kullanacak.
- **Alt-Tab:** yerleşim aynı (ekranın ortasında macOS Tahoe gibi boydan boya şerit, kullanım sırasına göre simgeler); davranış, tuşlar ve fare değişmedi. Şerit kitin Popover camı (`Lens::surface_pane`, köşesi kitin popover yarıçapı 26; uçları ekranın dışında kaldığı için yalnızca uzun kenarları görünüyor). Seçim kitin Tabs merceği: seçim değişince mercek simgeden simgeye kayıyor (klavye için `Tabs::choose` eklendi, tıklamayla aynı yol), durunca düz vurguya dönüyor (açık camda beyaz, koyu camda koyu gri); mercek buzluyken seçili simge kitin "front layer"ı gibi üstte yeniden çiziliyor. Açılış ve kapanış kitin Dialog hareketi (`DialogMotion`: 0,92'den yayla büyüme ve belirme, 0,15 sn'de küçülüp solma); tetikleyicisi olmayan bir yüzey için kitteki hareket bu. Alttaki yazı (`w`/`o` kapsamı, ya da aynı uygulamanın pencerelerinde başlık) `agentwm-ui` ile boyanıyor, kendi cam hapının üstünde; rengi camın açık ya da koyu çıkmasına göre değişiyor. Cam kapalıyken düz koyu şerit çiziliyor.
- **Alt-Tab, sahibinin denemesinden sonra (L6a düzeltme):** artık boydan boya şerit yok. Simgeler ekranın tam ortasında (yatay ve dikey) köşeleri yuvarlak bir panelin içinde; köşe kitin popover yarıçapı 26. Panelin genişliği içindeki uygulama sayısından geliyor: iki yanda simgelerin üstündeki ve altındaki kadar boşluk, n simge ve aralarında n−1 boşluk; yüksekliği sabit. Açıkken pencere sayısı değişirse panel de ona göre büyüyüp küçülüyor. Panel ekrana sığmazsa (iki yanda 24 px pay kalarak) simgeler, boşluklarla birlikte, sığana kadar küçülüyor (en az 16 px). Panelin ve yazı hapının camı kitin berrak camı (`Lens::clear_pane`: Popover camının şekli, kenar kırılması ve ince çizgisi, ama buzlanma ve bulanıklık yok); koyu sayfada artık kararmıyor, arkasını bükerek gösteriyor. Seçim artık mercek değil: duran vurgunun şekli hiç büyümeden, buzlanmadan yalnızca yeni simgeye kayıyor (kitin Tabs kayma yayı `springs::SLIDE`, yalnızca konum için). Açılış ve kapanış değişmedi (Dialog hareketi: 0,92'den büyüyerek gelme, kısa küçülüp solma); istenirse o da değiştirilebilir. Görüntüler `target/karsilastirma/l6/alttab2/` (açık/koyu; 2 ve 5 pencereyle açılış, kayarken, kaydıktan sonra, yazı, kapanış).
- **Alt-Tab, ikinci deneme sonrası (L6a düzeltme 2):** sahibi panelin cam olmasından vazgeçti, seçici cam olsun istedi. Panel artık düz: kitin camsız popover yüzeyi (`bg-popover` = `--background`: açıkta #fbfbfc, koyuda #08090a; `border-border`: açıkta siyah %8, koyuda beyaz %7,5; gölge `ui/navigation-menu.tsx`'teki popover gölgesi `0 16px 48px -12px rgba(0,0,0,.25), 0 2px 6px rgba(0,0,0,.05)`; renkler kitin `styles.css`'inden). Kitte bu yüzey opak, bizde de öyle. İşlemcide `own_ui::paint_panel` ile bir kez boyanıp saklanıyor (gölge payı her yanda 72 px); açılışta yalnızca resim büyütülüyor, durgunken boyama yok. Konumu, genişlik kuralı ve köşesi (26) aynı. Açık mı koyu mu olacağı, panelin arkasında görünmeyen berrak bir camın (`clear_pane`, saydamlık 0) okuduğu sayfa tonundan; cam kapalıyken koyu. Yazı hapı da aynı düz yüzey (köşesi yüksekliğinin yarısı). Seçici artık kitin Tabs merceği tam basılı hâliyle (berrak: buzlanma yok; `tabs::selection_lens`): simgenin önünde durup onu büküyor; seyahat esnemesi, basma ışığı, iniş parıltısı ve gölgesi yok, kırılması hafif (`SELECTION_REFRACT` 4 tasarım birimi, renk ayrışması 0, büyütme 0,03; ilk denemede Tabs kırılmasının yarısıyla simge kenar ortalarında açık mavi dikenlere ve koyuda yeşil/turuncu çizgilere çekiliyordu, başsız testte seçicinin kenar ortası artık aynı kenarın çeyreğiyle aynı renkte olmalı; görüntüler ve 4× kırpıntılar `target/karsilastirma/l6/alttab4/`), boyu sabit; yalnızca solu `springs::SLIDE` ile kayıyor. Görüntüler `target/karsilastirma/l6/alttab3/`.
- **Kenar bozulması incelemesi:** `alttab2/light-moved.png`'deki kancalar hata değil, kitin yüzey camının (`surface_pane`/`clear_pane`) "radyal bükme"si: `radialBend` kitin `engine.ts`'indekiyle birebir aynı; yön kenarın normali değil panelin ortası, gücü `radial` 0,065 × ekran boyu (1280×720'de yatay 83, dikey 47 px'e kadar), `bend_curve` 12 yüzünden yalnızca kenardaki 1–2 px'lik şeritte. Bu yüzden ortaya yakın kenarı kesen koyu çizgi en dış satırda iki yana 50 px'e kadar yayılıp kanca yapıyor (ölçüm: 8 px'lik çizgi en dış satırda 72 px, iki satır içeride 24 px, beşinci satırda normal). Panel artık cam olmadığından Alt-Tab'da yok; shell'in Dialog, Toast ve Popover camlarında aynı bükme duruyor. Rust-glass'ın mercek yolu (düğmeler, adalar, seçici) ayrıca incelendi: köşede ve düz kenarda dikiş, kopya dışına taşma ya da kayma görülmedi; ölçek 1 ve 2'de kenar bükmesi aynı mantıksal miktarda (`glass_bends_its_rim_by_the_same_logical_amount_at_scale_one_and_two`). Düğmelerde kenara yakın yatay çizginin kenar boyunca kıvrılması merceğin kendi kırılması. Daha yumuşak istenirse önerilen (uygulanmadı): yüzey camında `radial` 0,065 → 0,02 ve `bend_curve` 12 → 4 (kanca en çok ~25 px, daha geniş bir şeride yayılır, keskin kanca yerine yumuşak bir eğri olur). Kırpıntılar `target/karsilastirma/l6/rim/`. Yan gözlem: başsız agentwm'de ölçek 2'de duvar kâğıdı 2 kat büyük çiziliyor gibi (1280 px'lik resimdeki x=300 çizgisi mantıksal 600'de çıktı); ayrıca bakılmalı.
- **Kanıt:** birim testleri (açılış/kapanış, merceğin kayması, animasyonsuz hâl, yazının tonu, tuvalin yalnızca değişince boyanması); başsız testte açık ve koyu pencereler üstünde açılma, seçimin kayması, yazı ve kapanma; görüntüler `target/karsilastirma/l6/alttab/`. İşlemci payı (`switcher_frame_bench`, release): durgun kare ortalama 0,005 ms, p95 0,005 ms; seçim ve yazı değişirken ortalama 0,008 ms, p95 0,005 ms, yazının yeniden boyandığı karede en çok yaklaşık 0,5 ms. Camın kendisi GPU'da üç mercek.
- **Alt-Tab, üçüncü deneme sonrası (L6a düzeltme 3):** sahibi düz siyah paneli, seçicinin arada ışınlanmasını ve sert geliş/gidişi beğenmedi. Panel artık buzlu: arkasında kitin yüzey camı (`surface_pane`) kırılma, radyal bükme, büyütme, renk ayrışması ve kenar eğimi sıfır, bulanıklık 28 px (`switcher::frost_glass`), yani yalnızca bulanıklaştırıyor; üstüne işlemcide boyanan panel yarı saydam: açıkta #f6f6f8, koyuda #202124, %80 örtücü (`popover::frosted`). Kenar çizgisi, gölge, boyut kuralı, ortalama ve köşe aynı; yazı hapı da aynı malzeme (kendi cam yuvası). Açık/koyu seçimi artık bu bulanık camın okuduğu tondan. Cam kapalıyken panel eskisi gibi opak. Seçicinin ışınlanma sebebi: switcher dururken kare çizilmiyor, saat ise ilerliyordu; sonraki Tab'ın ilk karesinde `dt` bütün bekleme kadar oluyor ve kitin analitik yayı (`Spring::step`) bir adımda hedefe varıyordu. Düzeltme: `Look::tick` durgunluktan sonraki ilk kareye 0 veriyor, sonra bir kare en çok 1/30 sn; ayrıca açıkken liste değişince (pencere gelip gidince, panel genişleyince) seçici artık yerine konmuyor, olduğu yerden kayıyor; yalnızca ilk açılışta yerinde başlıyor. Sondan başa dönüş de aynı yoldan kayıyor. Geliş/gidiş kitin `DialogMotion`'ı, yeni `DialogFeel` ile yumuşatılmış: 0,96'dan kritik sönümlü yay (omega 15, zeta 1, taşma yok, ~0,3 sn), 0,25 sn belirme; gidiş 0,22 sn'de 0,96'ya küçülme ve solma (kitin ease-out eğrisi). Görüntüler `target/karsilastirma/l6/alttab5/`.
- **Alt-Tab, dördüncü deneme sonrası (L6a düzeltme 4):** sahibi paneli yeterince geçirgen bulmadı (Windows panelleri gibi istedi), açılışı takılır, kapanışı arkada açık renkli iz bırakır buldu.
  - **Malzeme** (geçmiş; düzeltme 5'te buzlu liquid glass ile değiştirildi, akrilik kodu kaldırıldı): panel ve yazı hapı artık Windows 11'in Acrylic'i. Tarif ve değerler microsoft-ui-xaml'dan (github.com/microsoft/microsoft-ui-xaml, commit `9acd38c`, MIT): `controls/dev/Materials/Acrylic/AcrylicBrush.cpp` ve `AcrylicBrush_themeresources.xaml`'daki `AcrylicBackgroundFillColorDefaultBrush` (açılır menülerin malzemesi). Açıkta TintColor #FCFCFC, TintOpacity 0, TintLuminosityOpacity 0,85, FallbackColor #F9F9F9; koyuda TintColor #2C2C2C, TintOpacity 0,15, TintLuminosityOpacity 0,96, FallbackColor #2C2C2C; bulanıklık (`sc_blurRadius`) 30 mantıksal px standart sapma, kumlanma (`sc_noiseOpacity`) %2. Adımlar `AcrylicBrush.cpp`'deki gibi: arkası bulanıklaşıyor; "parlaklık" katmanı (W3C luminosity karışımı: arkanın tonu ve doygunluğu, tint renginin parlaklığı) %85/%96 örtüyor; "renk" katmanı (W3C color karışımı: tint'in tonu, alttakinin parlaklığı) %0/%15; üstüne %2 gürültü. Microsoft'un kodunda iki karışımın adları ters (kodun kendi yorumunda yazıyor), burada yaptıkları işe göre. Kenar çizgisi WinUI'nin `SurfaceStrokeColorFlyout`'u (`Common_themeresources_any.xaml`: açıkta siyah #0F, koyuda #33), gölge eskisi gibi. Cam kapalıyken FallbackColor düz. Gürültü Microsoft'ta 256 px'lik bir resim; burada pikselin karması (hash), aynı %2 ile. Bulanıklık kitin `frosted()`'ındaki 32 dokunuşlu sarmal, mipmap'ler üstünde. Akrilik compositor'ın kendi küçük GL programı (`glass/acrylic.rs`); işlemcideki eşi (`own_ui/acrylic.rs`) testlerde değerleri ve karışımları denetliyor. Açık/koyu seçimi eskisi gibi arkadaki sayfanın tonundan (Windows'ta sistem temasından).
  - **Açılışın takılması:** başsız agentwm'e 144 Hz ve kare kaydı eklendi (`AGENTWM_HEADLESS_HZ`, `AGENTWM_HEADLESS_TRACE`; adımlı saat `AGENTWM_HEADLESS_STEPPED`, her kareyi PNG olarak kaydetmek `AGENTWM_HEADLESS_DUMP`). Ölçüm (debug derleme, 1280×720): açılırken her kare 11–14 ms sürüyordu, çünkü panelin tonu (`Look::dark`) açılırken yavaşça değişiyor ve panel her karede işlemcide baştan boyanıyordu (41 kare boyunca); 6,9 ms'lik bütçeye sığmadığı için iki yenilemede bir kare çıkıyor, hareket kare başına 13,9 ms ilerliyordu. İlk karede ayrıca `dt` 0'dı, ikincisi 33 ms'lik sıçramaydı. Düzeltme: panelin işlemcide boyanan kısmı (yalnızca kenar ve gölge) yalnızca açık ya da koyu, ikisi de Alt+Tab'a basılınca (görünmeden 150 ms önce) boyanıp saklanıyor; ton geçişi GPU'da akrilikte. Akrilik ve seçici cam programları ilk karede değil önceden derleniyor. `Look::tick` artık bir kareyi ekran yenilemesinin tam katı kadar ilerletiyor (kare biraz erken ya da geç başlasa da adım eşit), dinlenmeden sonraki ilk kare bir yenileme kadar. Sonra: kare ortalama 2–3,5 ms, en çok ~6,5 ms (debug), her yenilemede yeni kare, her adım 6,94 ms. Oturumun ilk açılışında resimlerin GPU'ya ilk yüklenmesi yüzünden ilk karede bir yenileme kaçıyor; sonraki açılışlarda kaçmıyor.
  - **Kapanıştaki iz:** panelin arkasındaki buzlu cam kitin `Lens::with_opacity`'siyle soluyordu; bu saydamlaştırmıyor, yalnızca bulanıklığı, kırılmayı ve kenar çizgisini azaltıyor. Panel solarken arkada sayfanın yüz katmanıyla (rgFace) açılmış, giderek keskinleşen bir kopyası tam örtücü kalıyor, kapanış bitince birden kayboluyordu. Seçici camda da aynısı vardı. Akrilik artık gerçek saydamlıkla soluyor; kitin cam programına bütün çıktıyı çarpan bir `uFade` eklendi (`LiquidElement::faded`), seçici onunla soluyor. Akriliğin kopyaladığı alanın tamamı kendi geometrisi sayılıyor, yani altı her karede yeniden çiziliyor; kendi eski görüntüsünü bulanıklaştıramaz.
  - **Kanıt:** `alt_tab_draws_a_new_evenly_moved_frame_on_every_refresh_while_it_opens` (koyu, açık, renkli zeminde iki açılış; eski kodda kalıyordu), `alt_tab_fades_in_and_out_without_leaving_a_trail` (adımlı saatle her kare: panelin ve gölgesinin dışı zeminle birebir aynı, içi saydamlığının izin verdiğinden fazla değişmiyor), akrilik değer ve karışım birim testleri, panelin tonla yalnızca bir kez boyandığı testi. Görüntüler `target/karsilastirma/l6/alttab6/` (`dark|light|busy-open.png`, `*-opening-every-2nd-frame.png`, `*-closing-every-2nd-frame.png`).
- **Alt-Tab, beşinci adım (L6a düzeltme 5): buzlu liquid glass panel.** Sahibi panelin arkasına buğulu bir liquid glass istedi. Panel ve yazı hapı artık kitin buzlu yüzey camı (`Lens::surface_pane`: Popover/Dialog/Toast'un camı; bulanıklık 10,25, buzlanma 0,6, karışım 0,89, doygunluk 1,5, ince kenar çizgisi, rust-glass malzemesi) ve compositor'ın kendi cam çizicisinden geçiyor (`switcher::panel_glass`, `glass::own_elements`). Temanın tinti ve arkadakinin hafif izi (bölüm 8) buzlanması kadar ona da geliyor. Kendi rengi sabit (`fixed_color`): açıkta 0,93 gri (kitin beyazı opak beyaz kart gibi duruyordu), koyuda kitin Card'ındaki koyu gri (40/255), simsiyah değil; açık/koyu seçimi eskisi gibi camın okuduğu sayfa tonundan.
  - **Kenar:** kitin yüzey camındaki kancaların sebebi radyal bükmeydi (radial 0,065, bend_curve 12, refract 44). Yalnızca bu panelde yumuşatıldı: `RIM_RADIAL` 0,02, `RIM_BEND_CURVE` 4, `RIM_REFRACT` 12, renk ayrışması ve büyütme 0. Shell'in Dialog/Toast/Popover değerleri değişmedi (birim test denetliyor). Başsız testte ince siyah/beyaz çizgili zeminde kenarın altındaki çizgilerin izi en çok ~3 px kayıyor (sınır 4 px); 4× kırpıntılarda kanca, diken, çizik yok.
  - **Cam üstünde cam:** seçici kitin berrak Tabs merceği, panelin önünde ayrı bir cam yuvasında (`OWN_UI + 1`); arkasını çizildiği anda okuduğu için altındaki buzlu paneli ve simgeyi görüyor. Seçicinin sayfa rengi buzlu camın ortalaması (`own_ui::frosted::fallback`), böylece hale, dikiş ya da çift kararma yok (görüntülerde denetlendi; açık zeminde seçici çok hafif, berrak cam olduğu için).
  - **Solma ve hız:** panel camı da `uFade` ile bütün olarak soluyor (iz yok); işlemcide yalnızca gölge boyanıyor, açık ve koyu birer kez. 144 Hz başsız ölçüm (debug): açılırken kare ortalama 2,4–3,4 ms, en çok ~6,5 ms, her yenilemede yeni ve eşit adım, açılırken yeniden boyama yok. Akrilik programı yerine liquid glass programı önceden derleniyor.
  - **Kaldırılanlar:** `glass/acrylic.rs`, `own_ui/acrylic.rs`, `AcrylicElement`, `PanelLook::Acrylic*` (yerine `PanelLook::Glass` ve cam kapalıyken buzlu camın ortalama renginde düz `GlassFallback`). WinUI araştırması yukarıda geçmiş olarak duruyor.
  - **Kanıt:** birim testler (`the_panel_is_the_kits_frosted_glass_with_a_gentle_rim`, `the_panel_takes_the_theme_tint_as_frosted_glass_does`, `without_glass_the_panel_is_the_frosted_glass_average_colour`), başsız `alt_tab_is_frosted_glass_whose_rim_draws_no_hooks_over_sharp_lines` ve eski Alt-Tab testleri. Görüntüler `target/karsilastirma/l6/alttab7/`: `light|dark|colour-2|5.png`, `rim-*.png` (4×), `*-moving.png`, `*-label.png`, `*-opening|closing-every-2nd-frame.png`.
- **Alt-Tab, altıncı adım (L6a düzeltme 6): açık zeminde beyaz kart değil, daha az bulanık.** Sahibi açık zeminde panelin bembeyaz olduğunu ve bulanıklığın fazla olduğunu söyledi.
  - **Sebep:** rust-glass'ın yüzü (`rgFace`) buzlu camda arkadakini 0,62–1 aralığına sıkıştırıp beyaza doğru kaldırıyor; üstüne 0,6 buzlanmayla 0,93 gri geliyordu. Sonuç arkada ne olursa olsun ~0,94–0,96: başsız ölçümde beyaz zeminde 244, açık gri (230) zeminde 240, pastelde 241, yazılı açık pencerede 236 parlaklık; yani açık gri sayfadan daha açık, neredeyse düz (pastelde sapma 0,78, yazıda 2,0) bir kart. Başsızda 255'e kırpılmıyor; gerçek ekranda temanın tinti ve iç parıltı bunu biraz daha yukarı itip bembeyaz gösteriyor olabilir (bu kısım ölçülmedi, tahmin).
  - **Düzeltme** (yalnızca bu panel, `switcher::panel_glass`, `own_ui::frosted`): açıkta kendi rengi 0,93 → 0,70 gri, buzlanma 0,6 → 0,3 (koyuda 0,6 ve 40/255 aynı); buzlanma azalınca yüzün kaldırması da azalıyor. Bulanıklık 10,25 → 5, karışım 0,89 → 0,7. Cam kapalıyken düz renk (`FALLBACK_LIGHT`) yeni ortalamaya (~0,88) çekildi. Tema tinti buzlanmayla ölçeklendiği için açıkta biraz daha hafif.
  - **Ölçüm** (panelin üst şeridi, parlaklık ortalama / sapma; önce → sonra): beyaz 243,9 → 231,8; açık gri (230,3) 240,2 → 225,1; pastel (233,0, sapma 5,35) 240,6 / 0,78 → 225,8 / 1,34; yazılı açık pencere (sapma 78,7) 235,5 / 2,0 → 214,3 / 9,5; koyu 36,4 → 36,3; renkli 98,0 / 6,6 → 98,6 / 7,2. Hiçbir yerde 250 üstü piksel yok.
  - **Kanıt:** başsız `alt_tab_panel_is_light_frosted_glass_over_light_pages_and_never_a_white_card` (önceki değerlerle açık gri, pastel ve yazıda başarısız), birim test `the_panel_is_the_kits_frosted_glass_with_a_gentle_rim` yeni değerlerle; eski Alt-Tab testleri geçiyor. Görüntüler `target/karsilastirma/l6/alttab8/`: `white|lightgrey|pastel|text|dark|colour.png` (sonra), `before-*.png` (önce), `compare-*.png` (panel önce solda, sonra sağda).
- **Alt-Tab, yedinci adım (L6a düzeltme 7): açıkken griden beyaza kayma.** Sahibi 144 Hz ekranda açık zeminde panelin önce grileştiğini, sonra beyazlaştığını söyledi.
  - **Sebep:** geri besleme değil (panelin kopyası ve yoklaması kendini görmüyor; başsızda hasarlı çizimle, 1/1,25/1,5/2 ölçekte, shell açıkken 2 sn boyunca kayma yok). Panelin tonu (`Look::dark`) yeni açılışta bir önceki açılışta okunan sayfa tonundan başlıyordu (`Look::light`, yoklamanın eski durumu). Önceki açılış koyu pencerelerin üstündeyse açık sayfada koyu camla (40/255, 0,6 buzlanma: ~126 gri) açılıyor, yoklama yeni sayfayı okuyunca önce yoklamanın kendi geçişi (0,12 sn), sonra `TONE_FADE` (0,12 sn) ile ~1 sn'de açık görünüme (~232) kayıyordu. Ölçüm (beyaz zemin, panel parlaklığı): 200 ms 168, 300 ms 138, 500 ms 200, 1 sn 231, 2 sn 232. Koyu zeminde tersi (141 → 36).
  - **Düzeltme:** yeni açılışın ilk karesinde switcher eski okumayı siliyor (`Look::light` NaN) ve panelin, seçicinin, yazı hapının yoklamaları (`Probe::forget`, yoldaki eski okumalar da atılıyor) unutuyor; altındaki sayfanın ilk okuması (1–2 kare sonra, açılış solmasının başında) hemen alınıyor, geçiş yok. Açıkken altındaki sayfa değişirse eskisi gibi yumuşakça geçiyor. Shell'in camlarında aynı `Look` geçişi yok; yoklama uzun aradan sonraki ilk okumada zaten hemen atlıyor (ölçülmedi, koddan).
  - **Kanıt:** başsız `alt_tab_panel_keeps_its_colour_while_it_is_held_open` (önce ters tonlu pencerelerde bir açılış; 300 ms–2 sn arası 3 seviyeden fazla değişmemeli; eski kodda beş zeminin hepsinde başarısız), birim test `a_new_opening_takes_the_tone_of_the_page_under_it_now_not_the_last_ones`. Görüntüler `target/karsilastirma/l6/alttab9/` (100 ms, 500 ms, 1 sn, 2 sn; `before-*` eski kod).
- **Alt-Tab, sekizinci adım (L6a düzeltme 8): malzeme görünümden (appearance), sayfadan değil.** Sahibi macOS'teki gibi istedi: koyu temada koyu bir cam, arkaya göre biraz açılan; açık temada açık bir cam, arkaya göre biraz koyulaşan. Araştırma bölüm 9'da.
  - **Değişiklik:** panelin açık mı koyu mu olacağı artık altındaki sayfanın tonundan değil, config'teki `[theme] appearance = "dark" | "light"`'tan (varsayılan `dark`, canlı yükleniyor). Yoklama (probe) artık panelin tonunu seçmiyor; 40d6a7e'deki "eski açılışın tonu" hatalarının sınıfı da böylece kalktı. Açılış görünümün malzemesini hemen alıyor; yalnız açıkken config değişirse 0,12 sn'de geçiyor.
  - **Malzeme (`switcher::Material`, bölüm 9'daki tarife göre):** arkadaki bulanık görüntü 1,8 kat doygunlaştırılıyor; sonra koyuda "lighten" tint katmanı gibi 0,16'nın altı gösterilmiyor (açıkta "darken" gibi 0,94'ün üstü gösterilmiyor); üstüne gri dolgu: koyuda 0,12 beyaz %62, açıkta 0,97 beyaz %70. Gölgelendiricide kitin yüz yeniden eşlemesinin yerine bu aralık (`Lens::backdrop_range`, `uBackdropRange`) kullanılıyor. Bulanıklık, yumuşak kenar, seçici, DialogFeel hareketi, uFade, tema tinti ve arkadakinin izi aynı. Seçici ve yazı hapı da görünümü izliyor.
  - **Ölçüm** (başsız, panelin üst şeridi, parlaklık 0–255, 2 sn): koyu: beyaz 115,9, açık gri 95,1, koyu gri 43,1, siyah 34,9, renkli 76,4; açık: beyaz 244,8, açık gri 233,0, koyu gri 192,1, siyah 172,9, renkli 214,7. Yani arkadaki zemin koyu camı ~81 seviye, açık camı ~72 seviye oynatıyor; aynı zeminde koyu ile açık arası en az ~110 seviye. Açılış solması bittikten (500 ms) sonra 2 sn'ye kadar değişim 0.
  - **Kanıt:** birim testler `dark_glass_lightens_over_bright_pages_and_light_glass_darkens_over_dark_ones`, `the_material_comes_from_the_appearance_not_the_page_under_it`, `the_panel_is_the_kits_frosted_glass_with_a_gentle_rim`; config testi `the_appearance_is_dark_by_default_takes_light_and_refuses_others`; başsız `alt_tab_panel_material_follows_the_appearance_and_the_page_only_nudges_it` (eski alttab8/alttab9 testlerinin yerine: 2 görünüm × 5 zemin, önce ters tonlu pencerelerde bir açılış). Görüntüler `target/karsilastirma/l6/alttab10/` (`<dark|light>-<zemin>.png`, `grid.png`: üst sıra koyu, alt sıra açık).
- **Tema (2026-12-20): tek tema sistemi, her yerde.** Hiçbir bileşen açık mı koyu mu olacağını artık arkasındaki sayfadan seçmiyor; arkadaki yalnızca malzemeyi biraz oynatıyor (macOS gibi, bölüm 9).
  - **Tek ayar:** `[theme] appearance = "dark" | "light"` (yazılmazsa temanın hazır ayarındaki gibi; `agentwm` için koyu). agentwm'in kendi arayüzü (Alt-Tab), shell'in camı ve yazıları ve programlara söylenen (GNOME'un `color-scheme`'i: GTK, portal, Qt, tarayıcılar, Electron) hep bundan. Eski `color_scheme` bir sürüm daha çalışıyor, uyarıyla (`agentwm check-config` ve günlük yazıyor); ikisi birden varsa `appearance` kazanıyor; `color_scheme = "default"` artık yok (hazır ayarınki alınıyor, uyarıyla). Config kaydedilince her şey canlı değişiyor.
  - **Tek tanım (`agentwm_gfx::theme`, saf; Wayland/Smithay yok):** her görünüm için `Tokens`. Değerler kitin kendi açık/koyu tokenlarından ve bölüm 9'daki tariften, yeni görünüm yok:

    | Token | Açık | Koyu |
    |---|---|---|
    | `page` (camın yapıldığı sayfa) | beyaz | 0,06 gri |
    | `panel` (buzlu panel, Alt-Tab `Material`) | doygunluk 1,8, aralık [0, 0,94], dolgu 0,97 %70 | doygunluk 1,8, aralık [0,16, 1], dolgu 0,12 %62 |
    | `panel_fallback` (camsız) | #e0e1e3 | #2c2c2e |
    | `clear` (berrak cam rengi) | beyaz | siyah |
    | `card` (Card camı) | beyaz, buzlanma 0,85 | 40/255, buzlanma 0,62 |
    | `tabs_lens`, `selected_segment` | beyaz | 64/255 |
    | `control_track` (Switch/Slider yolu) | siyah %5 | beyaz %8 |
    | `text` / `text_secondary` / `text_tertiary` | 23 / 82 / 115 | beyaz / 163 / 163 |
    | `destructive` / `system_red` / `alert_red` / `system_blue` | kitin red-600, systemRed, Dialog kırmızısı, systemBlue (açık) | aynılarının koyusu |
    | `separator` (popup kenarı) | siyah %8 | beyaz %79 |
    | `highlight` (liste/menü vurgusu) | siyah %8 | beyaz %12 |
    | `shadow` (popup gölgesi) | (20, 48, 0,105) + (3, 10, 0,045) | (22, 55, 0,34) |

    Arkadakinin izi: `theme::shade` camın açıklığını görünümün ucundan (koyu 0, açık 1) sayfaya doğru en çok `PAGE_NUDGE` = 0,12 kaydırıyor, ortayı (0,5) asla geçmiyor; `theme::surface` camın yapıldığı sayfa rengini aynı oranda arkadakine yaklaştırıyor. Tint (`glass_tint`, `background_tint`) eskisi gibi.
  - **Protokol:** `agentwm-glass-v1` sürüm 2. Yeni `theme` olayı (seri numarası, görünüm, accent, tint rengi, tint miktarı, arkadakinin izi; renkler 0xRRGGBB): cam nesnesi yapılınca ve config her değiştiğinde yeni seriyle gönderiliyor. Eski sayfa tonu `tone` olayı yalnızca sürüm 1 nesnelerine, o da görünümden (sayfadan değil) gidiyor. `lens_light` kaldı ama artık camın görünümden çıkan, en çok 0,12 kaydırılmış açıklığı. Shell sürüm 2 istiyor; `toned` ve sayfa tonu mantığı shell'den kalktı, açık/koyu yalnızca `theme`'den.
  - **Compositor:** kitin bütün camlarının tonu (`glass/liquid.rs`, `themed`) ve eski ada camının uyarlanan tinti (`glass.rs`) görünümden; yoklama (probe) yalnızca hafif kayma ve arkadakinin rengi için. Alt-Tab malzemesi `theme::Material`. Ekran paylaşım etiketi ve izin sorusu zaten sayfadan ton almıyordu (sabit renkler), değişmedi.
  - **Bileşenler:** `agentwm-ui`'nin ve galerinin açık/koyu renk çiftleri `Tokens`'tan (`Colour::TEXT`, `SECONDARY`, `TERTIARY`, `INVERSE`, `DESTRUCTIVE`, `SYSTEM_RED`; vurgu, kontrol yolu, Tabs seçimi, seçim mavisi, Dialog kırmızı/mavisi, popup gölgesi). Her bileşenin `dark` değeri zaten camın tonundan geliyordu; o ton artık temadan. Hareket, saklanan tuvaller, hasar, durgunken çizmeme ve Alt-Tab düzeltmeleri aynı.
  - **Kanıt:** birim testler (`agentwm_gfx::theme`, config'te varsayılan/takma ad/hazır ayar/yeniden yükleme, `every_glass_keeps_the_themes_tone_over_white_and_black_pages`, kaynak koruması `nothing_reads_the_page_for_light_or_dark`); başsız `the_shell_is_told_the_theme_on_bind_and_on_every_reload` ve `the_appearance_not_the_page_picks_light_or_dark`; ızgaralar `target/karsilastirma/l6/theme/<sayfa>.png` (üst sıra koyu, alt açık; sütunlar beyaz, açık gri, koyu gri, siyah, renkli), tek tek kareler `tiles/`, önceki derlemeninkiler `before/`.
  - **Sayfa üstündeki yazı ve berrak cam (2026-12-21).** Sahibinin kararı: doğrudan sayfaya çizilen yazı (ör. kaydırma sayfasındaki saat ve "Time to wake up") ve tonu taşıyamayacak kadar berrak camın üstündeki yazı, mürekkebini altındaki sayfadan seçiyor; yoksa koyu görünümde beyaz sayfaya beyaz yazı düşüyordu. Buzlu camlar (paneller, kartlar, popup'lar, Alt-Tab, menüler, diyaloglar, bildirimler) eskisi gibi görünümden, yalnızca küçük kaymayla.
    - **Tek kural (`theme::ink_light`):** buzlanması `CLEAR_FROST` = 0,4'ün altındaki camda ve hiç camı olmayan yazıda sayfa karar veriyor (açık sayfada koyu yazı, koyu sayfada açık); 0,4 ve üstünde görünüm. Kitin varsayılan berrak düğmesi (0,6), kartlar ve paneller görünümde kalıyor; 0 ve 0,25 düğmeler sayfayı izliyor. Kaydırma düğmesinin yolu da sayfanın üstünde sayılıyor. Sayfa ortada gidip gelmesin diye `theme::page_is_light` 0,45 / 0,55 eşikli (yoklama bunu kullanıyor), dönüşte yazı 0,12 sn'de yumuşakça geçiyor.
    - **Camsız yazı sayfayı nasıl öğreniyor:** `agentwm-ui`'de yeni `Node::OnPage`; altına hiçbir şey çizmeyen bir "yoklama merceği" (`Lens::probe`, `probe_only`) koyuyor. Compositor bu merceğin altını diğer camlar gibi okuyor ama cam çizmiyor ve sonucu `lens_light` ile gönderiyor. Galeri sayfasının tamamı ve kaydırma sayfasındaki saat sütunu böyle sarıldı; Select'in başlığı da artık kontrolün camından değil sayfadan renk alıyor. Yeni çizim yalnızca sayfa eşiği geçince oluyor; durgunken çizim yok.
    - **Protokol:** sürüm değişmedi (2). `lens_light`'ın anlamı genişledi: "üstüne çizilenin okunacağı açıklık"; buzlu camda eskisi gibi, berrak camda ve yoklamada sayfanın açıklığı. `probe_only` merceğin JSON'unda yeni, varsayılanı kapalı alan; v1/v2 programları aynı çalışıyor.
    - **Kanıt:** birim testler `clear_glass_and_bare_content_take_the_page_frosted_glass_the_appearance`, `a_page_turns_only_past_the_far_end`, `ink_light_properties`, `only_clear_glass_and_bare_content_read_the_page_for_their_ink`; kaynak koruması `nothing_reads_the_page_for_light_or_dark` artık kuralın yalnızca `glass/liquid.rs` ve `glass/probe.rs`'te kullanılmasına izin veriyor; başsız `text_on_the_page_and_on_clear_glass_follows_the_page`. Izgaralar yeniden üretildi, öncekiler `before2/`.
- **L6b (2026-12-21): bildirimler, izin soruları ve paylaşım etiketi yeni bileşenlerle.** Yeni `pieces.rs`; hepsi `own_ui` ile bir kez işlemcide boyanıyor, Alt-Tab'ın buzlu camında (`switcher::panel_glass`, yumuşak kenar: `RIM_RADIAL` 0,02, `RIM_BEND_CURVE` 4, `RIM_REFRACT` 12) duruyor, hareketi Alt-Tab gibi bütün yenilemelerle adımlanıyor ve `uFade` ile bütün olarak soluyor; açık/koyu yalnızca `[theme] appearance`'tan. Cam kapalıyken düz panel (`GlassFallback`).
  - **Bildirim = kitin Toast'u:** köşe 22, en az 360×72 (uzun yazıda en çok 640 geniş, satırlar sarılıyor, en çok 12 satır), solda 28'lik yuvarlak simge (hata kırmızı-600 "!", not yeşil-600 "i"), başlık 14 kalın, gövde %70 (hatada eş aralıklı yazı), sağda kitin × düğmesi (yalnızca görüntü). Kitin geliş hareketi (0,8'den yay ω16 ζ0,6, 0,2 sn belirme) ve gidişi (0,15 sn'de 1,03'e büyüyüp solma). Yeni bir bildirim eskisinin yerine yeniden geliyor (tek bildirim tutulduğu için kitin yığını yok). Yeri eskisi gibi üst orta.
  - **İzin sorusu = kitin Dialog'u:** köşe 38, en az 420 geniş, başlık 17 kalın, gövde 15 (%70, satır 20), ek cevaplar satırı, 48 yüksek iki kapsül düğme (iptal: yazı renginin %10'u, onay: systemBlue). Ekranın ortasında, arkası kitin karartmasıyla (0,3). Devredilen adım aynı görünüm ama üst ortada ve karartmasız. Hareket `DialogFeel` (Alt-Tab'ınki). Düğmeler tuşları gösteriyor; tıklama yolu eklenmedi, girdi yönlendirmesi değişmedi.
  - **Paylaşım etiketi:** sağ üstte buzlu hap içinde kırmızı (kitin red-600'ü, iki görünümde aynı) rozet, beyaz yazı. Programlara giden görüntüde yine yok.
  - Üçü de her şeyin önünde (ajan pencereleri ve programların camı dahil) çiziliyor.
  - **Kanıt:** birim testler `pieces::tests` (Toast/Dialog hareketi, ikinci ekranın adımlamaması, durgunken boyamama, sarma); başsız `own_pieces_take_the_appearance_over_white_and_black_pages`, `own_pieces_come_and_go_without_a_trail`, `own_pieces_move_evenly_on_every_refresh_and_rest_without_painting`, güvenlik `agent_input_cannot_answer_the_prompt_or_stop_the_share_tag`; eski testlerin piksel yoklamaları yeni görünüme uyarlandı (`config_reloads_by_itself_and_errors_show_on_screen`, `agents_reach_the_users_desktop_only_after_the_user_says_yes`). Izgaralar `target/karsilastirma/l6/l6b/<parça>.png` (`own_pieces_grids`, üst sıra koyu, alt açık), kareler `l6b/frames/`.
  - Kalan: kitin üç bildirimlik yığını (bizde aynı anda tek bildirim var); × ve düğmeler tıklanmıyor.

## 4. Zorluk ve süre

- En zor kısım L1: 730 satırlık shader'ı aynen taşıyıp her uniform'u doğru beslemek ve kendi GL programına geçmek. Bir hata görünüşü bozar ama nerede olduğu yan yana karşılaştırmada hemen belli olur.
- En uzun kısım L5: bileşenlerin toplamı yaklaşık 700 KB TypeScript. Her biri ayrı bir hareket tasarımı içeriyor.
- L4 yol haritasındaki 7.2'nin yerini alır; L5 ve L6, 7.3 (metin) ve 7.4 (arayüz kütüphanesi) ile birlikte yürür.

## 5. Mevcut işe etkisi

- Apple'a göre ayarlanmış cam (lens, clear, regular, WWDC karşılaştırmaları) `main`'in geçmişinde kalır; yeni motor onun yerini alır.
- Cam kapatılabilir kalır (`[glass] enabled`, `glass` özelliği).
- Yeni Alt-Tab (macOS Tahoe şeridi) ve duvar kağıdı slaytı yerinde kalır; Alt-Tab L6'da yeni bileşenlerle yeniden çizilir.

## 6. Cam görünümü: rust-glass

- Camın malzemesi artık [rust-glass](https://github.com/MasterKPG/rust-glass)'tan (commit `92ca11a`, MIT/Apache-2.0) alındı: kenardaki kırılma eğrisi (çeyrek daire eğim, kenarda ince dışa bükülen halka), renk ayrışması, yüz (canlılık ve açık/koyu cama göre parlaklık aralığı), iç gölge ve iç parıltı, dış çizginin hemen içindeki koyu çizgi, yüzeyin kıvrıldığı yumuşak bant ve kenar ışığı.
- Kenar ışığı artık tam dış çizgide başlıyor. Eski camda parlak çizgi kenardan yaklaşık 2 px içerideydi; arada ışıksız (üstelik iç gölgeyle koyulaşan) ince bir şerit kalıyordu. O şerit kalktı.
- Bileşenler, şekilleri, yerleşim ve hareketler (yaylar, basma, sürükleme, erime, damlalar) hâlâ kitten (`bilalgursen/liquid-glass` `ce60ac1`). Buzlu cam rust-glass'ın `REGULAR`, berrak cam `CLEAR` malzemesini alıyor; arası buzlanmaya göre karışıyor. Açık/koyu ton, camın altındaki yüzeyin renginden.
- Kitin üst yansıması, iç halkaları, kostik ışığı ve çerçeve parıltısı çıkarıldı; gölge, basma ışığı, imleç ışığı, komşu yansıması ve kenar çizgileri (outline düğmeler) kitteki gibi kaldı.
- Aynı malzeme Switch, Checkbox ve Slider'ın kendi gölgelendiricisinde de var.

## 7. Shell karesinin süresi

- Shell her karenin her aşamasını ölçüp günlüğe yazıyor (`phases pre= layout= step= ... upload= fpaint= front= commit=`). `shell_frame_bench` testi (elle, `--ignored`) her galeri sayfasını başsız agentwm'de açıp imleçle gezdiriyor, tıklıyor, yazı yazıyor ve her aşamanın ortalama/p95/en büyük süresini basıyor. `shell_gallery_shots` aynı sayfaların ekran görüntülerini adımlı saatle alıp öncekilerle karşılaştırıyor.
- Zamanın çoğu çizime değil, her karede yeni tuval açıp bütün yüzeyi baytlara çevirmeye gidiyordu (her karede megabaytlarca yeni bellek), bir de yazıları her karede iki kez baştan şekillendirmeye.
- Yapılanlar: tuvaller (sayfa ve camın üstündeki katman) kareden kareye saklanıyor, yalnız boyalı yer siliniyor ve baytlara çevriliyor; compositor'a yalnız değişen alan bildiriliyor. Şekillendirilmiş yazılar önbellekte. Bayta yuvarlama `round` çağrısı yerine aynı sonucu veren hızlı yoldan. Köşe uzaklığı düz kenarlarda `hypot` çağırmıyor. Çıkan pikseller değişmedi (birim testleri eski yolla bire bir aynı çıktığını gösteriyor).
- Ölçüm (başsız, release, tüm kare ms, ortalama/p95; aynı makinede compositor da çalışırken):

| sayfa | önce | sonra |
|---|---|---|
| buttons | 8,65 / 11,27 | 1,47 / 1,83 |
| group | 6,37 / 7,52 | 0,86 / 1,31 |
| cards | 10,60 / 10,79 | 4,37 / 6,71 |
| select | 7,90 / 9,03 | 2,03 / 6,25 |
| menu | 6,78 / 8,38 | 1,82 / 6,29 |
| tabs | 5,29 / 8,19 | 1,23 / 1,80 |
| popover | 7,04 / 12,28 | 3,46 / 8,09 |
| controls | 5,59 / 8,57 | 3,98 / 5,34 |
| input | 4,04 / 5,47 | 0,49 / 0,67 |
| search | 5,27 / 8,55 | 0,99 / 1,28 |
| dialog | 9,46 / 17,01 | 4,84 / 11,87 |
| accordion | 6,00 / 8,81 | 1,63 / 1,98 |
| toast | 8,98 / 12,00 | 4,47 / 5,35 |
| action | 8,17 / 9,00 | 1,96 / 2,94 |
| slide | 18,98 / 20,32 | 6,27 / 7,04 |
| date-reel | 7,23 / 11,42 | 3,50 / 4,40 |
| counter | 4,83 / 8,12 | 1,44 / 1,73 |
| sweep | 3,95 / 5,11 | 0,69 / 0,93 |

- Dinlenirken shell çizmiyor (`the_shell_draws_nothing_at_rest` testi). Badge (akan yazı) ve slide (parıltı) dinlenmede de çiziyor; kitte de öyle (badge'in döngüsü ve slide'ın sonsuz CSS parıltısı durmuyor), o yüzden bunlar durdurulmadı.

### İkinci tur: boyamanın kendisi

- Kart gölgesi her piksel için bir kez hesaplanıp maske olarak saklanıyor; gölge yerinden oynamadıkça karede yalnız saklı maske harmanlanıyor. Açılan yüzeylerin (select, menü, popover, dialog, toast) gölgesi hareket ederken doğrudan, satır satır ve dalsız (derleyicinin vektörleştirebileceği) bir döngüyle çiziliyor; iki kare aynı kalınca o da maskeye dönüyor.
- Dialog'un karartması, ekranın deliğe uzak satır ve sütunlarında `hypot` çağırmıyor (orada sonuç her zaman tam karartma). Köşeli dolgu ve temizleme sütun başına önceden hesaplanıyor.
- Date reel'de her satırın yazısı bir kez çizilip saklanıyor; karede yalnız yerine taşınıp büzülüyor. Taşıma, kaynakta boya olmayan satır ve sütunları atlıyor.
- Tuvalden baytlara çevirmede bir önceki karedekiyle aynı kalan satırlar yeniden çevrilmiyor, eski baytlar kopyalanıyor; compositor'a da yalnız değişen satırlar bildiriliyor.
- Hepsi eski kodla bire bir aynı bitleri veriyor: eski fonksiyonlar `paint_ref.rs` içinde test için duruyor ve birim testleri rastgele girdilerle bayt bayt karşılaştırıyor.
- Ekran görüntüsü testi (`shell_gallery_shots`): adımlı saat dosyası artık yarım okunamıyor (yana yazılıp üzerine taşınıyor) ve tıklamanın basma/bırakma olayları ayrı karelere düşüyor (aynı karede kalınca tıklama hiç görülmüyordu). Eski ve yeni kod arasında sayfaların çoğu en fazla 1-3/255 farklı; bu, aynı kodun iki çalışması arasındaki farkla aynı. Slide (254) ve action (81) aynı kodla iki çalışmada da farklı çıkıyor; sebebi bulunamadı, bu iki sayfa piksel karşılaştırmasında güvenilir değil.
- Ölçüm (aynı test, release, tüm kare ms, ortalama/p95; makinedeki gürültü yüzünden ±%20 oynuyor):

| sayfa | önce | sonra |
|---|---|---|
| buttons | 0,98 / 1,17 | 1,16 / 1,46 |
| group | 0,38 / 0,53 | 0,52 / 0,90 |
| badge | 0,24 / 0,29 | 0,44 / 0,62 |
| cards | 5,58 / 6,14 | 2,36 / 3,11 |
| select | 1,13 / 4,32 | 1,40 / 5,20 |
| menu | 1,81 / 5,68 | 1,37 / 4,99 |
| tabs | 1,19 / 1,79 | 0,83 / 1,34 |
| popover | 3,42 / 7,90 | 2,93 / 7,26 |
| grow-menu | 1,73 / 5,92 | 1,38 / 5,03 |
| controls | 3,69 / 4,35 | 1,51 / 2,02 |
| input | 0,52 / 0,68 | 0,35 / 0,53 |
| search | 0,98 / 1,16 | 0,58 / 0,87 |
| dialog | 4,69 / 8,97 | 3,54 / 8,57 |
| accordion | 1,65 / 1,98 | 1,21 / 1,81 |
| toast | 4,42 / 5,21 | 2,31 / 4,03 |
| action | 1,98 / 3,00 | 1,35 / 2,22 |
| slide | 6,21 / 7,04 | 4,59 / 5,62 |
| date-reel | 3,35 / 4,16 | 2,26 / 3,04 |
| counter | 1,49 / 1,83 | 1,13 / 1,52 |
| sweep | 0,68 / 0,81 | 0,68 / 0,92 |

- Kalan: açılan yüzeylerin açılış karelerinde (select, menu, popover, grow-menu, dialog p95 5-8,6 ms) zamanın çoğu artık ön katmanın baytlara çevrilmesine ve her karede yeniden boyanan büyük gölgeye gidiyor; slide dinlenirken hâlâ ~4,6 ms (pist ve düğmeler her karede yeniden boyanıyor). Bunlar için kareler arasında değişmeyen parçaları (pist, düğme) saklamak ya da çevirmeyi hızlandırmak gerekiyor.

### Üçüncü tur: çevirme, paylaştırma, iç satırlar

- Ölçünce görülen: başsız testte shell iki kare arasında boşta beklediği için işlemci yavaş saatte çalışıyor; aynı iş sürekli çalışırken ölçülenden 3-4 kat uzun sürüyor. Asıl yük bellekte büyük alanları gezmek (tuval piksel başına 16 bayt).
- Tuvalden baytlara çevirme derleyicinin vektörleştirdiği düz bir döngüyle yapılıyor (eski yolla bayt bayt aynı, test var). Önceki turdaki yavaş SIMD denemesinin yerine bu.
- `agentwm-ui` içinde birkaç işçi iş parçacığı bir kez açılıp bekliyor (`par`); büyük işler satır bantlarına bölünüp aynı anda yapılıyor: tuvalin baytlara çevrilmesi ve silinmesi, hareket eden açılır yüzey gölgesi, köşeli silme, dialog karartması, taşıma (blit), slide pisti. Satırlar birbirinden bağımsız olduğu için sonuç aynı bitler.
- Köşeli dolgu, silme, gölge ve slide pistinde her satırın köşeden uzak iç kısmı için uzaklık bir kez hesaplanıyor (orada formül sütundan bağımsız); yalnız köşelerde piksel başına hesap kalıyor.
- Taşımada her sütunun örnekleme yeri satırdan bağımsız olduğu için bir kez hesaplanıyor.
- `hypot` çağrısı, glibc'nin yaptığı gibi çift duyarlıkta karekökle satır içinde hesaplanıyor (bit bit aynı; test milyonlarca rastgele değerle karşılaştırıyor).
- Hepsi `paint_ref.rs` içindeki eski yollarla rastgele girdilerle bayt bayt karşılaştırılıyor.
- Ekran görüntüsü testi: slide sayfası saatin dakikasını (gerçek zaman) gösterdiği için iki çalışma arasında farklı çıkıyordu. Adımlı saatle (`AGENTWM_SHELL_CLOCK`) shell artık sabit bir an (2026-01-05 09:41 UTC) kullanıyor; slide her çalışmada aynı. Eski ve yeni kod arasında slide dahil her sayfa en fazla 3/255 farklı; bu, aynı kodun iki çalışması arasındaki farkla aynı. Action sayfası aynı kodla da iki çalışmada farklı çıkıyor (ilk tıklamadan sonra düğmede, 81/255'e kadar); shell'de gerçek zamana bağlı bir şey bulunamadı, compositor tarafındaki cam zamanlaması olabilir; açık kaldı.
- Ölçüm (aynı test, release, tüm kare ms, ortalama/p95):

| sayfa | önce | sonra |
|---|---|---|
| buttons | 1,16 / 1,46 | 1,04 / 1,40 |
| group | 0,52 / 0,90 | 0,54 / 0,83 |
| badge | 0,44 / 0,62 | 0,46 / 0,68 |
| cards | 2,36 / 3,11 | 2,40 / 3,17 |
| select | 1,40 / 5,20 | 0,85 / 2,21 |
| menu | 1,37 / 4,99 | 0,78 / 2,17 |
| tabs | 0,83 / 1,34 | 0,72 / 1,37 |
| popover | 2,93 / 7,26 | 1,46 / 3,37 |
| grow-menu | 1,38 / 5,03 | 0,85 / 2,58 |
| controls | 1,51 / 2,02 | 1,35 / 1,73 |
| input | 0,35 / 0,53 | 0,31 / 0,49 |
| search | 0,58 / 0,87 | 0,49 / 0,73 |
| dialog | 3,54 / 8,57 | 1,94 / 4,10 |
| accordion | 1,21 / 1,81 | 0,94 / 1,48 |
| toast | 2,31 / 4,03 | 1,76 / 2,34 |
| action | 1,35 / 2,22 | 1,03 / 1,64 |
| slide | 4,59 / 5,62 | 3,01 / 4,05 |
| date-reel | 2,26 / 3,04 | 1,94 / 2,49 |
| counter | 1,13 / 1,52 | 0,83 / 1,22 |
| sweep | 0,68 / 0,92 | 0,70 / 1,01 |

- Kalan (p95 3 ms üstü): dialog (~4,1; her karede bütün yüzeyi karartma ve büyük gölge), slide (~4,0; parıltı yüzünden sayfa her karede baştan boyanıyor), popover (~3,4), cards (~3,2). Slide için parıltı dışındaki her şeyi saklayıp yalnız parıltı bandını boyamak bit bit aynı sonucu garanti etmiyor (sonraki çizimlerin bandın üstüne düşmediğini bilmek gerekiyor), o yüzden yapılmadı.

## 8. Camın rengi (tint): tema rengi ve arkadakinin hafif izi

Durum (2026-12-20): yapıldı. Sahibi Alt-Tab panelinin akrilik olmasından vazgeçti (sonra buzlu bir liquid glass olacak, bu adımda yapılmadı); önce camın renginin macOS'teki gibi olmasını istedi: ana renk temadan, arkadakine göre de neredeyse görünmeyecek kadar hafif bir değişim.

### macOS bunu nasıl yapıyor (araştırma)

- **Duvar kâğıdı tinti (Mojave'den beri, "Allow wallpaper tinting in windows").** WWDC18 "Introducing Dark Mode" (oturum 210) dökümünde anlatılıyor ([nonstrict.eu dökümü](https://nonstrict.eu/wwdcindex/wwdc2018/210/), [Apple oturum sayfaları](https://developer.apple.com/videos/play/wwdc2018/210/)): pencerenin *arkasındaki masaüstü parçasından* örnek alınıyor, o alanın *ortalama rengi* çıkarılıyor ve bu renk griyle karıştırılarak pencerenin arka plan rengi yapılıyor. Renk canlı: pencere ekranda taşındıkça güncelleniyor. Kontroller de opaklıkları yüzünden bunun biraz daha azını alıyor. Accent rengi "Graphite" seçilince tint tamamen kapanıyor. Etkilenenler: koyu görünümdeki pencere arka planı, sayfa altı arka planı ve içerik arka planı malzemeleri; açık görünümde bu malzemeler tintsiz (WWDC18 "Advanced Dark Mode", oturum 218). Bu renkler okunduğunda (RGB) tint içlerinde görünmüyor; yani tint malzemenin çiziminde, sistem tarafında ekleniyor. [512 Pixels'in Mojave yazısı](https://512pixels.net/?p=15134) da etkiyi "griyi masaüstü resmiyle uyumlu hâle getiren", ince bir renk sıcaklığı kayması diye anlatıyor; "Reduce transparency" açıkken azalıyor ama kalkmıyor.
- **Ne kadar?** Apple bir sayı vermiyor. Bilinen: ortalama renk griyle karıştırılıyor, sonuç "hafif". Karışımın oranı, ortalamanın nasıl alındığı (tam ortalama mı, ağırlıklı mı) ve pencere taşınırken geçişin süresi belgelenmemiş; bunlar çıkarım.
- **Accent rengi (System Settings > Appearance).** Mavi (varsayılan), mor, pembe, kırmızı, turuncu, sarı, yeşil, grafit; uygulamalar bunu `NSColor.controlAccentColor` ile okuyor. Vurgu rengi seçim ve kontrollerde kullanılıyor; Graphite duvar kâğıdı tintini de kapatıyor. Renk değerleri burada Apple'ın sistem renklerinden (blue #007AFF, purple #AF52DE, pink #FF2D55, red #FF3B30, orange #FF9500, yellow #FFCC00, green #28CD41, graphite #8E8E93); HIG Color sayfası otomatik okunamadı, değerler bilinen sistem renkleri (hafızadan, sürümler arasında az farklı olabilir).
- **macOS 26 Tahoe: Liquid Glass "Clear / Tinted".** 26.1 ile Appearance'a geldi. "Tinted" camı renklendirmiyor, daha opak ve kontrastlı yapıyor; Mac'te fark çok küçük, açık görünümde neredeyse görünmüyor ([MacRumors](https://www.macrumors.com/2025/11/03/apple-releases-macos-tahoe-26-1/), [Six Colors](https://sixcolors.com/post/2025/11/soaping-up-liquid-glass-less-transparency-more-contrast/), [Eclectic Light](https://eclecticlight.co/2025/11/05/appearance-revisited-get-tahoe-26-1-looking-in-better-shape/), [TechCrunch](https://techcrunch.com/2025/10/20/apple-will-let-users-roll-back-the-liquid-glass-look-with-new-tinted-option)). Simge ve widget stilindeki "Tinted" ayrı bir şey: simgeler seçilen tek renkle çiziliyor. Berrak cam arkasını olduğu gibi gösterdiği için ayrıca bir arka plan tinti almıyor (Apple bunu açıkça yazmıyor; tintin yalnızca arka plan malzemelerinde anlatılmasından çıkarım).

### agentwm'de

- **Config (`[theme]`, canlı yükleniyor):** `glass_tint` = `"accent"` (varsayılan; temanın `accent` rengi), bir renk (`"#rrggbb"`) ya da macOS adlarından biri (`blue`, `purple`, `pink`, `red`, `orange`, `yellow`, `green`, `graphite`; grafit gri olduğu için renk vermez). `glass_tint_amount` (0–1, varsayılan 0,08): camın bu rengin tonundan ne kadar alacağı. `background_tint` (0–1, varsayılan 0,05; 0 = kapalı): camın arkasındaki ortalama renge ne kadar yaslanacağı.
- **Hesap (`agentwm-gfx` `tint.rs`, saf):** iki renk de yalnızca *tonu* taşıyor: rengin kendisinden griliği (parlaklığı) çıkarılıyor ve kalan kısım, miktarıyla çarpılıp camın rengine ekleniyor; yani açık cam açık, koyu cam koyu kalıyor. Arkadaki renk çok canlıysa tonu en çok 0,35'e kısılıyor, böylece macOS'teki gibi düşük doygunlukta bir iz kalıyor. Varsayılanla (0,05) en canlı arka plan bile camı her kanalda en çok ~4–6 seviye (255 üzerinden) kaydırıyor.
- **Arkadaki ortalama nereden:** camın zaten kullandığı ölçüm (`glass/probe.rs`): cam altındaki ekran kopyası GPU'da mipmap'lerle küçük bir ızgaraya indiriliyor ve beklemeden (PBO) okunuyor; açık/koyu seçimi için zaten her camda yapılıyordu, tint için ek okuma ya da ek GPU işi yok. Renk 0,18 sn'lik zaman sabitiyle yumuşatılıyor (yeni zemine yaklaşık yarım saniyede varıyor), pencere geçerken titremiyor. Yerleşince kare istenmiyor; durgunken yeniden çizim yok.
- **Hangi cam ne alıyor:** buzlu cam ikisini de buzlanması (`frost`) kadar alıyor; berrak cam (buzlanma 0, ör. Alt-Tab seçicisi) hiçbirini almıyor (macOS'te de tint arka plan malzemelerinde). Kendi rengi olan cam (kitin "tinted" malzemesi, ör. mavi Save düğmesi) rengini koruyor, yalnızca arkadakinin izini alıyor. Alt-Tab'ın akrilik paneli ikisini de alıyor. Shell'in camları da compositor'ın cam çizicisinden geçtiği için aynı.
- **Kanıt:** `tint.rs` birim testleri (parlaklık değişmiyor, gri tema + gri arka plan = değişiklik yok, 0 = kapalı, güç sınırlanıyor, kırmızı ve mavi arkada fark küçük ve sınırlı), config testleri (varsayılanlar, adlar, renkler, aralık dışı hata), `liquid.rs`'te malzemeye göre ağırlık testi; başsız `the_glass_takes_the_theme_tint_and_a_faint_hint_of_what_is_behind_it`: aynı düğme galerisi ve Alt-Tab kırmızı/mavi/yeşil/gri zeminde, varsayılan ile `background_tint = 0` arasındaki fark her pikselde en çok 5–6 seviye ve kırmızı zeminde kırmızıya, mavide maviye doğru; gri zeminde 0–1. Mavi ve pembe tema rengi aynı zeminde belirgin fark veriyor; config kaydedilince renk canlı değişiyor. Görüntüler `target/karsilastirma/l6/tint/` (`blue-<zemin>-*.png`, `blue-<zemin>-strength0-*.png`, `pink-<zemin>-*.png`, `theme-blue|theme-pink-*.png`; `*-buttons.png` ve `*-alttab.png`).

## 9. macOS panellerinin malzemesi: görünüm (appearance) ve arkadaki

Durum (2026-12-20): araştırıldı, Alt-Tab'da yapıldı (L6a düzeltme 8). Sahibinin gözlemi: macOS'te koyu temada panel koyu ama arkaya göre biraz açılıyor, açık temada açık ama arkaya göre biraz koyulaşıyor.

### Bilinen (kaynakla)

- **Görünüm malzemeyi seçiyor, arkadaki değil.** AppKit'te `NSVisualEffectView`'ın malzemeleri (`.hudWindow`, `.popover`, `.menu`, `.sidebar`, `.underWindowBackground`, …) anlamsal; açık mı koyu mu çizileceği pencerenin `effectiveAppearance`'ından (Aqua / Dark Aqua) geliyor. `blendingMode = .behindWindow` pencerenin arkasındaki masaüstünü, `.withinWindow` pencerenin kendi içeriğini karıştırıyor; `state` (`.followsWindowActiveState`, `.active`, `.inactive`) etkin olmayan pencerede malzemeyi düz renge çeviriyor. HIG "Materials" sayfası da iki karıştırma kipini ve malzemeyi "görünen rengine göre değil, anlamına göre seç, sistem ayarları görünümünü değiştirir" kuralını yazıyor ([HIG Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [NSVisualEffectView](https://developer.apple.com/documentation/appkit/nsvisualeffectview)). Malzeme listesi ve `state` ayrıntısı API belgesinden, hafızadan; sayfa bu oturumda yalnız başlık olarak okunabildi.
- **Liquid Glass (macOS 26).** HIG'e göre "regular" çeşit arkadaki içeriği bulanıklaştırıp *parlaklığını ayarlıyor*, okunurluk için; sistem bileşenlerinin çoğu (uyarılar, kenar çubukları, popover'lar) bunu kullanıyor. HIG'in örnek resimleri: regular cam koyu zeminde daha koyu, açık zeminde daha açık görünüyor. "Clear" çeşit çok saydam; parlak zeminde %35 opaklıkta koyu bir karartma katmanı öneriliyor. visionOS'ta ayrı karanlık mod yok, cam arkasının parlaklığına uyuyor; macOS'te ise görünüm var ([HIG Materials](https://developer.apple.com/design/human-interface-guidelines/materials)).
- **CABackdropLayer tarifi (tersine mühendislik).** `NSVisualEffectView`'ın altında özel `CABackdropLayer` ve `CAFilter`'lar var: `gaussianBlur` (`inputRadius`), `colorSaturate` (`inputAmount`) ve bir tint katmanı. Açık kaynak bir "DIY NSVisualEffectView" ([gist torarnv/8b915957…](https://gist.github.com/torarnv/8b915957196d1a88e6e2fa81c67be8cb), aynı içerik [wwwonka çatalı](https://gist.github.com/wwwonka/e606e4319566a2a01b52715341158876), revizyon `bc90d605`) bu tarifi şu sayılarla kuruyor: bulanıklık yarıçapı 30, doygunluk 2,5; her efektte bir arka plan rengi (beyaz düzeyi, alfa) ve bir tint katmanı (beyaz düzeyi, karıştırma kipi):
  - `dark`: arka plan 0,12 / 0,45; tint 0,16, **lighten** (arkadakinin 0,16'dan koyusu görünmüyor)
  - `ultraDark`: 0,12 / 0,80; tint 0,01, lighten
  - `light`: 0,97 / 0,70; tint 0,94, **darken** (0,94'ten açığı görünmüyor)
  - `ultraLight`: 0,97 / 0,85; tint 0,94, darken; `mediumLight`: 1,0 / 0,30, tint 0,94 darken; `mediumDark`: 1,0 / 0,40, tint 0,84 darken
  - kenar çizgisi opaklığı 0,25, kalınlığı 0,5; gölge siyah 0,8, yarıçap 20. Kodda yorum satırındaki yedek yol "PlusD" karıştırma kipini ve görünüme göre "D"/"L" malzemesini seçiyor (kullanılmıyor).
  Bu sayılar Apple'ın kendi dökümü değil, onu taklit eden birinin değerleri; ama yapı (bulanıklık → doygunluk → lighten/darken tint → yarı saydam dolgu) Apple'ın katman zinciriyle uyuşuyor.

### Çıkarım (kaynak yok, gözlem ve hesaptan)

- Sahibinin gördüğü "koyu cam arkaya göre açılıyor, açık cam koyulaşıyor" etkisi ayrı bir uyarlama gerektirmiyor: yarı saydam dolgu arkadakinin bir kısmını geçiriyor. Koyu dolgu (%45–80) beyaz zeminde açık kalanı geçirdiği için açılıyor; açık dolgu siyah zeminde koyuyu geçirdiği için koyulaşıyor. Lighten/darken tint katmanı da öbür ucu kesiyor: koyu cam siyahta simsiyah olmuyor, açık cam beyazda bembeyaz olmuyor. Apple'ın görünüme göre ayrıca bir "itme" yaptığına dair kaynak bulamadım; bu yüzden eklenmedi.
- Cmd-Tab, Kontrol Merkezi, menüler ve Spotlight'ın hangi malzemeyi kullandığı (`.hudWindow`, `.menu`, `.popover`) ve Tahoe'daki tam sayılar belgelenmemiş. WWDC18 210/218 ve WWDC25 219/356 oturumlarının dökümleri bu turda okunmadı; Tahoe'nun "Liquid Glass" panelleri için sayı bulunamadı.
- Gerçek macOS ekran görüntüsü bu turda indirilmedi (lisansı açık bir kaynak bulunamadı); karşılaştırma yalnızca yukarıdaki tarif ve sahibinin gözlemiyle.

### agentwm'deki tarif (`agentwm_gfx::theme::Material`, eskiden `switcher::Material`)

- Sıra gölgelendiricideki gibi: bulanık arka → doygunluk (Rec. 709 parlaklığı etrafında) → aralığa sıkıştırma (lighten/darken tint katmanı) → gri dolgu.
- **Koyu:** doygunluk 1,8; aralık [0,16, 1]; dolgu 0,12 beyaz, %62. Gist'teki `dark` (dolgu %45) beyaz zeminde ~0,6 parlaklığa çıkıp açık griye dönüyordu; dolgu %62'ye çıkarıldı ki beyazda da koyu gri kalsın (hesapla 0,45, başsızda 115/255).
- **Açık:** doygunluk 1,8; aralık [0, 0,94]; dolgu 0,97 beyaz, %70 (gist'teki `light` aynen).
- Doygunluk gist'teki 2,5 yerine 1,8 (renkli zeminde 2,5 bizim daha az bulanık camımızda çiğ duruyordu; çıkarım). Bulanıklık, sahibinin daha önce istediği yarı bulanıklıkta bırakıldı (`PANEL_BLUR` 5), Apple'ın 30'u değil.
- Temanın tinti ve arkadakinin izi (bölüm 8) dolgudan sonra, eskisi gibi çok hafif ekleniyor.

## 10. Camın maliyeti (2026-12-21)

Sahibi 144 Hz ekranda compositor'ın kendi cam parçaları (bildirim, izin sorusu, paylaşım etiketi, Alt-Tab) ekrandayken bütün pencere yöneticisinin FPS'inin düştüğünü gördü. Görünüm değişmeden üç sebep giderildi.

- **Her karede yeniden kopya:** her `LiquidElement` her karede yeni bir commit sayacı alıyordu; bu yüzden herhangi bir sebeple çizilen her karede (bir pencerenin animasyonu, video, kayan terminal) her camın altı, kenar payıyla birlikte yeniden kopyalanıyor (`BlitFramebuffer`), mipmap'leri yeniden yapılıyor ve yeniden bulanıklaştırılıyordu. Artık cam smithay'in "framebuffer effect" yolunu kullanıyor (`is_framebuffer_effect`, `capture_framebuffer`): hasar izleyici altını yalnızca altındaki öğelerin hasarı camın okuduğu alanla (gövde ve gölgelendiricinin okuduğu pay; artık öğenin geometrisi bu alan) kesişince yeniden kopyalatıyor. Camın commit'i yalnızca kendi şekli, değerleri, yeri ya da solması değişince değişiyor (`LiquidElement::settle`, ekran ve yuva başına anahtar). Durgun camın altı kopyalanmıyor; çizilmesi gerekince (ör. üstündeki bir şey değişti) eski kopyadan, yalnızca hasarlı dikdörtgenlere çiziliyor. Kopya dokuları ekran başına ayrı.
- **Yoklama (probe):** her çizilen karede kopya, mipmap ve PBO'ya `glReadPixels` yapıyordu (~0,6 ms). Artık yalnızca altı değiştiğinde ve en az 100 ms arayla (`probe::READ_EVERY`) okuyor; okunacak bir şey bekliyorsa 100 ms dolunca bir kare istiyor. Kendi tonunun değişmesi (okumadan sonra) yeni okuma istemiyor, yoksa kendini besleyen bir döngü oluyordu. Ama ton yumuşakça değişirken aynı karede altı da değişebilir (ör. açılırken altına sayfa geliyor); o kopya okunmazsa cam yanlış tonda kalıyordu. Bu yüzden ton durulunca, arada okunmamış bir kopya olduysa bir kez daha okunuyor. Yolda bir okuma varken kareler yalnızca 0,5 sn boyunca istenebiliyor (`FENCE_WAIT`); dönmeyen bir fence ekranı sonsuza dek çizdiremez.
- **Programlara giden görüntüler:** ekran paylaşımında her kare için yeni bir hasar izleyiciyle baştan çiziliyordu; bu her camı her karede yeniden kopyalatıyordu. Artık ekran başına bir izleyici saklanıyor; görüntü yine tam çiziliyor ama cam altı yalnızca değişince kopyalanıyor.
- **İzin sorusunun karartması:** commit'i karartma değerine bağlı; yalnızca solarken her karede bütün ekranı yeniden çizdiriyor, durgunken değil. L6c'de (Dynamic Island) karartma tümden kalkıyor.
- **Ölçüm** (başsız, 1280×720, 144 Hz, yalnızca değişeni çizen hasar modu, debug derleme, gerçek GPU; kare süresi ortalama / p95, iki koşunun ortalaması; önce → sonra):
  - Üstte duran hata bildirimi, uzakta (sağ alt çeyrekte) animasyonlu pencere: 1,24 / 2,26 ms → 0,80 / 1,45 ms; saniyede 0 kopya, 0 okuma.
  - Aynısı, pencere camın altında: 3,75 / 6,05 → 3,62 / 6,01 ms (alt gerçekten değiştiği için kopya gerekiyor; okumalar saniyede ~2–3).
  - İzin sorusu ve bildirim, altında animasyonlu pencere: 3,54 / 9,80 → 3,32 / 6,06 ms.
  - İzin sorusu ve bildirim, hiçbir şey kıpırdamıyor: 3,62 / 5,11 → 1,98 / 3,28 ms; 0 kopya.
  - Ekran paylaşılırken shell'in camı, altında animasyonlu pencere: 2,40 / 3,75 → 2,26 / 3,85 ms.
  - Ölçümler gürültülü (aynı makinede başka iş var); en büyük kazanç, camdan uzakta bir şey değişirken ve durgunken.
- **Kanıt:** başsız `resting_glass_is_copied_only_when_what_is_under_it_changes` (uzakta animasyon varken 1 sn'de 0 kopya, 0 okuma; altında animasyon varken kopya var, okuma en çok 12; eski kodda saniyede 144 kopya), ölçüm `glass_cost` (`--ignored`), test istemcisine `--animate`. Önceki cam, görünüm ve hız testleri geçiyor; `theme_grids` ve `own_pieces_grids` önceki derlemeyle (bc7f387) karşılaştırıldı:
  - İlk hâli (9bef549) bir yerde görünümü değiştirmişti: açık görünümde beyaz zemindeki kartlar beyaz yerine griye kaçıyordu (karede en çok 27, ortalama 3,29 fark; her koşuda aynı). Sebep yukarıdaki ton/okuma durumu; düzeltildi. Başsız `glass_reads_the_page_it_opens_over` bunu tutuyor (eski kodda kart rengi [231, 234, 240], şimdi beyaz).
  - Düzeltmeden sonra kalan farklar yalnızca canlı içerik ve kenar yumuşatma (sayılar DENEME.md'de); camın kendisi aynı.
  - Testin geçici klasör adı bütün zemin adlarını içerdiği için soket yolu çok uzuyordu ve `theme_grids` hiç çalışmıyordu; ad kısaltıldı.
