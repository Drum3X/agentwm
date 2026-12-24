# Cam: bugün geçerli teknik bilgi

Camın nasıl çalıştığı ve bozulmaması gereken kurallar. Nasıl bu hâle geldiği, ölçümler ve kanıtlar [arsiv/LIQUIDGLASS-gecmis.md](arsiv/LIQUIDGLASS-gecmis.md)'de. Görünüm kararları için [TASARIM.md](TASARIM.md) geçerli; kitten gelen bir sayı onunla çelişirse TASARIM.md kazanır.

§8, §9 ve §10 numaraları koddan anılıyor, değiştirme.

## 1. Kaynak

- Bileşenler, şekiller ve hareketler: [bilalgursen/liquid-glass](https://github.com/bilalgursen/liquid-glass) `ce60ac1` (MIT). "Çekme" hareketi [Glass-HQ/liquid-glass](https://github.com/Glass-HQ/liquid-glass) 0.0.2 (MIT).
- Camın malzemesi (kırılma, kenar ışığı, iç gölge): [MasterKPG/rust-glass](https://github.com/MasterKPG/rust-glass) `92ca11a` (MIT/Apache-2.0).
- Taşınan her dosyanın başında kaynak depo ve sürüm yazar.

## 2. Kim ne yapıyor

- **`agentwm-gfx`:** gölgelendirici, yaylar, sabitler, camın şekli (`Lens`). Wayland ve Smithay bilmez.
- **Compositor:** yalnız çizer. Ekranın görüntüsünü kopyalar, mipmap çıkarır, gölgelendiriciyi çalıştırır.
- **Shell:** her karede camın şeklini hesaplar ve kendi yüzeyiyle aynı `commit`'te gönderir; içerik ve cam birlikte hareket eder.
- **Compositor'ın kendi arayüzü (`own_ui.rs`):** `agentwm-ui` düğümlerini işlemcide boyar, camını protokolden geçmeden `glass::own_elements`'e verir. Yalnız gösterdiği şey değişince yeniden boyar.

## 3. Protokol: `agentwm-glass-v1` (sürüm 2)

- Program yüzeyi için cam nesnesi alır, merceklerini (JSON) karenin `commit`'iyle gönderir. Şimdilik yalnız layer-shell yüzeyleri. Ajanların programları bu globali görmez.
- `theme` olayı (seri, görünüm, accent, tint, miktarlar) nesne yapılınca ve her config değişikliğinde gelir. `lens_light`: üstüne çizilenin okunacağı açıklık. `tone` yalnız sürüm 1 için duruyor.
- `probe_only` mercek cam çizmez, yalnız altındaki sayfanın açıklığını okutur (`Node::OnPage`).
- Cam kapalıysa (`[glass] enabled`) programa "düz çiz" denir.

## 4. Açık mı koyu mu

- Tek kaynak `[theme] appearance`. Hiçbir bileşen bu kararı arkasındaki sayfadan vermez; sayfa yalnız en çok `PAGE_NUDGE` (0,12) kaydırır.
- Tek istisna mürekkep (`theme::ink_light`): doğrudan sayfaya çizilen yazı ve buzlanması `CLEAR_FROST` (0,4) altındaki cam, sayfayı izler. Eşik 0,45 / 0,55.

## 8. Camın rengi (tint)

- **Config (`[theme]`, canlı yükleniyor):** `glass_tint` = `"accent"` (varsayılan; temanın `accent` rengi), bir renk (`"#rrggbb"`) ya da macOS adlarından biri (`blue`, `purple`, `pink`, `red`, `orange`, `yellow`, `green`, `graphite`; grafit gri olduğu için renk vermez). `glass_tint_amount` (0–1, varsayılan 0 = tema rengi yok): camın bu rengin tonundan ne kadar alacağı. `background_tint` (0–1, varsayılan 0,16; 0 = kapalı): panellerin arkalarındaki ortalama renge ne kadar yaslanacağı; panel olmayan cam bunun `CLEAR_HINT` (0,3125) katını alır, yani eskisi gibi 0,05.
- **Hesap (`agentwm-gfx` `tint.rs`, saf):** iki renk de yalnızca *tonu* taşıyor: rengin kendisinden griliği (parlaklığı) çıkarılıyor ve kalan kısım, miktarıyla çarpılıp camın rengine ekleniyor; yani açık cam açık, koyu cam koyu kalıyor. Arkadaki renk çok canlıysa tonu en çok 0,35'e kısılıyor, böylece macOS'teki gibi düşük doygunlukta bir iz kalıyor. Varsayılanla en canlı arka plan bile paneli her kanalda en çok ~11, öteki camı ~3 seviye (255 üzerinden) kaydırıyor.
- **Arkadaki ortalama nereden:** camın zaten kullandığı ölçüm (`glass/probe.rs`): cam altındaki ekran kopyası GPU'da mipmap'lerle küçük bir ızgaraya indiriliyor ve beklemeden (PBO) okunuyor; açık/koyu seçimi için zaten her camda yapılıyordu, tint için ek okuma ya da ek GPU işi yok. Renk 0,18 sn'lik zaman sabitiyle yumuşatılıyor (yeni zemine yaklaşık yarım saniyede varıyor), pencere geçerken titremiyor. Yerleşince kare istenmiyor; durgunken yeniden çizim yok.
- **Hangi cam ne alıyor:** buzlu cam ikisini de buzlanması (`frost`) kadar alıyor; berrak cam (buzlanma 0, ör. Alt-Tab seçicisi) hiçbirini almıyor (macOS'te de tint arka plan malzemelerinde). Kendi rengi olan cam (kitin "tinted" malzemesi, ör. mavi Save düğmesi) rengini koruyor, yalnızca arkadakinin izini alıyor. Paneller (§9) ipucunun tamamını alıyor; damlası panel olan camda (açılan menü) düğme ve panel ayrı ayrı hesaplanıyor. Shell'in camları da compositor'ın cam çizicisinden geçtiği için aynı.

## 9. Panel malzemesi

- **Bütün buzlu paneller tek cam** (sahibinin kararı, 2026-12-24; macOS Tahoe'nun açık temadaki Dosya menüsüne yakın): açık ada, Alt-Tab, menüler, seçim listeleri, popover, dialog; aynı yüzeyi kullanan bildirim ve akordeon da. Sayılar tek yerde: `agentwm-gfx` `theme.rs` (`Material`, `PANEL_BLUR`, `CALM_*`); cama `Lens::as_panel` ile verilir.
- Sıra gölgelendiricideki gibi: bulanık arka → gri dolgu → arkadaki rengin izi (§8) → açıklık adımı (`calm`).
- **Dolgu %78**, gri **koyu 0,16**, **açık 0,945**. Doygunluk 1,0; cam kendisi renk ya da canlılık eklemez (`rgFace` panelde yok). Bulanıklık 5 px, bulanık olmayan resim karışmaz.
- Dolgunun grisi temanın ucudur, sayfa onu kaydırmaz (`panel_dark`); sayfa zaten camın içinden görünür: açık panel siyah sayfada 197, beyazda 244; koyu panel siyahta 32, beyazda 80 (255 üzerinden).
- **Açıklık adımı:** yalnız açıklığı, yazının 4,5:1 okunması için gereken yerde kısar: koyu panel en çok 0,32, açık panel en az 0,77 parlaklık; sınırdan 0,03 önce yumuşakça başlar. Siyaha ya da beyaza doğru ölçeklediği için ton değişmez. Aynı hesap Rust'ta (`theme::calm`) ve gölgelendiricide; sayılar gölgelendiriciye Rust'tan yazılır. Test: `panels_are_one_glass_whose_text_reads_over_plain_and_vivid_pages`.
- **Kenar** (`liquid/edge.rs`, `Lens::quiet_edge`): rust-glass'ın kenar ışığı, iç parıltısı, halesi, yansıttığı komşu rengi ve ince dış çizgi panelde yok. Yerine en dış mantıksal pikselde %15 beyaz çizgi ve dışarıda 8 px'te biten %20'lik yakın gölge var. Farenin parıltısı en çok %34; içe doğru yumuşak kısmı bunun 0,30'u. Kenar boyunca `e^-(mesafe/110)²` ile azalır, 220 px'te biter; fare kenardan 110 px'ten uzaksa hiç yoktur. Panele geçiş payıyla (`as_panel(share)`) birlikte gelir; açık adanın yanındaki ayrılmış adacıklar düğme ışığını korur (`keeping_its_light`). Protokol değişmedi: fareyi compositor bilir, shell'in panelleri aynı kenarı kendiliğinden alır. Testler: `glass_edge`.
- **Açık adanın geniş gölgesi** (`Lens::with_panel_shadow`, sayılar `edge.rs`): ölçüsü adayla büyümez (28 px yumuşak, 10 px aşağıda), kenardan başlar ve tuvalde sığacağı kadar yer açılır; kenardan uzaklaştıkça sayfa yalnız açılır, arada parlak şerit ya da düz kesik yok. Test: `the_shadow_only_fades_away_from_the_panel`.
- Berrak camdan büyüyen cam (ada, menü) bu malzemeye büyüdükçe geçer (`Lens::panel`, 0–1). Kart ve arama alanı kendi camında kalır.

## 10. Camın maliyeti: kurallar

- **Durgunken sıfır iş:** kopya, okuma ve yeniden çizim yok. Test: `resting_glass_is_copied_only_when_what_is_under_it_changes`.
- Cam, smithay'in "framebuffer effect" yolunu kullanır; altı yalnız hasar okuduğu alanla kesişince kopyalanır.
- Camın commit'i yalnız şekli, değerleri, yeri ya da solması değişince artar (`LiquidElement::settle`). Anahtar değerleri 1/4096'ya yuvarlar; yoksa ton yumuşarken kendini besleyen bir kopya döngüsü oluşur.
- Yoklama yalnız alt değişince ve en az 100 ms arayla okur (`probe::READ_EVERY`). Ton durulunca okunmamış kopya kaldıysa bir kez daha okur (test: `glass_reads_the_page_it_opens_over`). Bekleyen fence en çok 0,5 sn kare isteyebilir.
- Panel kenarındaki parıltı camın hemen üstünde ayrı bir öğedir (`glass::Glints`) ve arkasını okumaz: fare gezerken arka yeniden kopyalanmaz, yalnız parıltının değdiği kenar şeritleri çizilir. Fare her kenardan 110 px'ten uzaksa hiçbir şey çizilmez. Öğe, sönükken de panel durdukça listede kalır: gelip gitseydi ekrandaki her cam yeniden kopyalanırdı. Programlara giden görüntü (paylaşım, grim) parıltıyı ne ilerletir ne söndürür. Testler: `the_glint_moves_without_copying_what_is_behind`, `pictures_for_programs_leave_the_glint_alone`.
- Ekran kopyaları ekran başına tek hasar izleyici kullanır.
- Tam ekran karartma öğesi kullanma: solarken her karede bütün ekranı çizdirir.
- Ölçmek için: `cargo test --test headless glass_cost -- --ignored --nocapture`; shell karesi için `shell_frame_bench`.

## 11. Dynamic Island'ın davranışı

Her ekranın üst ortasında; not ve hata yalnız odaklı ekranda, soru ve adım çıktığı ekranda. Compositor çizer. Hareketi, şekilleri ve camı kütüphanenindir (`agentwm_ui::IslandMotion`), galerideki adayla aynıdır; camının yumuşak gölgesi vardır. Programlara giden görüntüde (paylaşım, ekran kopyası) yoktur.

- **Durgun:** odaktaki pencerenin başlığı, sığmazsa "…" ile. Ada berrak camdan bir düğmedir (`Material::CLEAR`, 32 px); büyüdükçe ya da içerik gösterdikçe buzlanır. Tıklama şimdilik yalnız his.
- **Düğme hissi:** durgun ada ve ayrılmış yan adacıklar kullanıcının faresiyle şişer, basınca ışıklanır, çekilince gelir. Ada içerik gösterirken gövdenin kendi hissi yoktur; yalnız kenarındaki parıltı kullanıcının faresini izler (§9). Üstündeki yazı camla kayar ama büyümez: yeniden boyanmadan keskin kalsın diye. Animasyonlar ya da cam kapalıyken his yoktur.
- **Not:** büyür, 2,5 sn sonra kendisi küçülür.
- **Hata:** × ya da Esc'e kadar açık kalır. Kapanınca solda tamamen kırmızı cam damla içinde "!" ayrılır; tıklanınca geri eriyip hatayı açar; hata düzelince kaybolur.
- **İzin sorusu:** alt alta liste; fare, rakam, oklar + Enter; Esc hayır. Vurgu "Bir kez"de başlar; fare listeden çıktıktan sonra ilk ok ya da Enter yalnız vurguyu satırında gösterir, cevap vermez.
- **Devredilen adım:** aynı liste; tıklama ya da Super+Enter / Super+Backspace. Oklar ve Enter pencereye gider. Ajan 30 sn boyunca cevabı sormazsa adım kendiliğinden kalkar.
- **Ekran paylaşımı:** paylaşım sürdükçe her ekranda, adanın sağında, içinde yalnız kırmızı nokta olan yan adacık durur; ada ne gösteriyorsa (başlık, not, hata, soru) onu göstermeye devam eder. Kimin paylaştığı adada yazmaz. Tıklama yalnız his.
- **Öncelik:** soru her zaman adayı ilk alır.
- **Güvenlik:** tıklama, hover, ok, Enter ve Esc yalnız kullanıcının kendi seat'inden (`may_grant`). Gerçek oturumda IPC girdisi sayılmaz. Ajan soruyu cevaplayamaz, vurguyu oynatamaz, hatayı kapatamaz, paylaşımı durduramaz, camı şişiremez, ışıklandıramaz, panellerin kenarındaki parıltıyı oynatamaz. Soruyu yalnız Ctrl, Alt, AltGr, Shift ya da Super olmadan basılan tuş cevaplar; yazı yazmak cevaplamaz: cevap olmayan her tuş 0,6 sn beklemeyi baştan başlatır (bir adımda bunu yalnız ilk beklemedeki Super kısayolları yapar); durdurma tuşu soru açıkken de durdurur, kararmış ekranı uyandıran girdi hiçbir şeyi cevaplamaz; yeni gelen, geri gelen ya da ekran değiştiren soru ve adım 0,6 sn cevap almaz. Soru açıkken ya da çıkmadan önceki 1 sn içinde yazı yazıldıysa vurgu görünmez, Enter ve rakamlar cevap vermez; önce ok tuşuna basmak ya da fareyi bir satıra getirmek gerekir, yeniden yazmak bunu geri alır. Esc her zaman hayırdır, tıklama her zamanki gibidir (Ctrl, Alt, Super kısayolları soru çıkmadan önce yazı sayılmaz; ajanın tuşları hiç sayılmaz). Satıra tıklamak için imlecin o liste çıktıktan sonra satırın üstüne gelmiş olması gerekir. Soru ve adım çıktığı ekranda kalır, odak başka ekrana geçse de; ancak o ekran çıkarılırsa taşınır, hiç ekran yokken cevap almaz. "Hayır" denen izni aynı ajan 5 dakika yeniden soramaz: istek soru çıkmadan reddedilir. Kullanıcının basılı tuttuğu camı yalnız kendi bırakışı bırakır; devralma ve kilit başlayınca cam kendiliğinden bırakır. Adanın altında kalan pencere, menü ve panel farenin hareketini ve kaydırmasını almaz; yalnız pencerede basılı başlayan iş adanın üstünde de sürer. Testler: `agent_input_cannot_answer_the_island_or_stop_the_share`, `only_the_users_own_pointer_moves_or_lights_the_islands_glass`, `the_glint_follows_only_the_users_pointer`, `synthetic_input_in_a_real_session_moves_no_glint`.
- **Kapanış** (sahibinin kararı, 2026-12-24): açık ada durgun hâline dönerken yazılar süreyi değil boyutu izler. Eski içerik yolun %60'ından %95'ine kadar söner, başlık %80'inden %98'ine kadar belirir; arada cam çok kısa süre (0,1 sn'den az) soluk yazılıdır, hiç boş kalmaz. Yarıda yeni içerik gelirse geçiş olduğu yerden sürer. Yeni açılmış, içeriği daha yarıya kadar bile belirmemiş ada ve durgun hâline 8 pikselden yakın içerik eskisi gibi 0,12 sn'de geçiş yapar. Animasyonlar kapalıyken hepsi hemen yerindedir. Galerideki ada da böyledir. Cam ve kenar da süreyi değil yüksekliği izler: haptan 24 px yüksekken bütünüyle panel, 1 px kala hapın kendi camı; açılırken de aynı, yarıda dönülürse olduğu yerden (`the_closing_glass_settles_with_its_shape`).
- **İçerik değişimi:** açılırken ya da bir içerik ötekine yerini verirken yeni içerik eskisi giderken 0,12 sn'de belirir, ada hiçbir karede boş kalmaz; ikisi aynı anda en çok yarı saydamdır (ikincisi 0,4'ü geçmez), belirenin yeri duracağı yerdir ve yarıda dönülürse geçiş olduğu yerden döner.
- **Hareket:** içerik camın o anki gövdesine kırpılır; büyüme yalnız camı ve resimleri oynatır, yeniden boyama yoktur.
