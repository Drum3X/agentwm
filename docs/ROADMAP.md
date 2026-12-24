# agentwm: plan

> **Askıda (2026-12-24).** Proje baştan ele alınıyor, bu plan artık geçerli değil. Bkz. [YENI-BASLANGIC.md](YENI-BASLANGIC.md).

Bu dosya yalnız **nerede olduğumuzu ve sıradaki işleri** tutar. Mimari ve kalıcı kararlar [MIMARI.md](MIMARI.md)'de, arayüz kuralları [TASARIM.md](TASARIM.md)'de, cam [LIQUIDGLASS.md](LIQUIDGLASS.md)'de, bekleyen elle denemeler [DENEME.md](DENEME.md)'de. Eski plan ve geçmiş [arsiv/](arsiv/) altında.

## Hedef

1. Günlük kullanılan, görsel olarak diğerlerinden üstün bir tiling pencere yöneticisi.
2. Ajanların birinci sınıf kullanıcı olduğu bir masaüstü: insanın yapabildiğini ajan yapısal bir API ile yapabilir, ajanın yaptığını insan görebilir ve durdurabilir.
3. Kendi shell'iyle tam bir masaüstü ortamı, tek tasarım diliyle.

## Durum (2026-12-24)

- **Bitti ve onaylandı:** Aşama 0–6 (pencere yöneticisi, ajan API'si, izinler, gerçek oturum, ajan araçları).
- **Aşama 7 (kendi shell'imiz) sürüyor.** Cam motoru, metin, shell protokolü, bileşen kütüphanesi (Button'dan Sweep'e ve Island'a), tek tema sistemi, camlı Alt-Tab, compositor adası ve tasarım rehberi (L7c) bitti; L7c sahibinin denemesini bekliyor.
- **Kalan:** C bölümü, C1'den başlayarak (A, B, S ve D kartları bitti).

## Nasıl çalışıyoruz

Kurallar [AGENTS.md](../AGENTS.md)'de. Özet:

1. İş **kart** olarak yürür: tek sonucu olan, 15–30 dakikada bitecek, tek commit'lik parça. Daha büyükse bölünür.
2. Kural olarak **bir işçi** çalışır; dosyaları çakışmayan kartlarda ikisi yan yana (ikincisi kendi worktree'sinde). İşçi yalnız ilgili testleri koşar, commit atar, rapor verir.
3. Kontrolleri ve kurulumu ana oturum başlatır; işçi beklemez. **Hızlı kontrol** (`scripts/check`) her kartta, push'tan önce; **tam kontrol** (`scripts/check --full`) ve **kurulum** (`scripts/install`) bir kez: istenen işlerin hepsi bitince. Tam kontrolden geçmeyen commit kurulmaz.
4. Görünen işlere, kodu yazmamış bir **denetçi** ajan `TASARIM.md`'ye göre bakar.
5. Tasarım kararı gereken kart, sahibi cevap vermeden başlamaz (**?** ile işaretli).

## A. Sağlamlaştırma (bitti)

Amaç: her kartın kontrolü hızlı ve güvenilir olsun.

| Kart | İş | Bitti sayılır |
|---|---|---|
| A1 ✓ | `scripts/check` ve `scripts/install` | Bitti (2026-12-23). Tam kontrol yaklaşık 4–5 dakika. |
| A2 ✓ | Titrek testler | Bitti (2026-12-23). Sabit beklemeler gerçek koşullara çevrildi; tam kontrol art arda 5 kez temiz, test adımı 230 sn yerine yaklaşık 100 sn. |
| A3 ✓ | `headless.rs` konulara bölündü | Bitti (2026-12-23). 17 dosya, en büyüğü 1.422 satır, test sayısı aynı. |
| A4 ✓ | `agentwm-ui` dosyaları konulara bölündü | Bitti (2026-12-23). Her dosya 1.500 satırın altında; testler aynı, galeri görüntüleri eskisiyle ölçüm oynaması dışında aynı. |
| A5 ✓ | Boşa çizilen kareler | Boşa çizim yokmuş: saniyede 144, her yenilemede çizen deneme ekranından geliyordu; gerçek ekranın kuralıyla sayı 0. Artık test bunu koruyor (`the_resting_island_draws_no_frames`). |
| A6 ✓ | Camsız derleme | Bitti (2026-12-23). Testler `--no-default-features` ile derleniyor ve `scripts/check` bunu her seferinde deniyor. |

## B. Ada kütüphaneye taşınır (şimdi)

Compositor'ın elle çizilmiş adası (`island.rs`) kalkar, yerine `agentwm-ui`'nin `island` ve `select_list` bileşenleri gelir. Davranış [LIQUIDGLASS.md](LIQUIDGLASS.md) §11'de; güvenlik kuralı değişmez.

| Kart | İş | Bitti sayılır |
|---|---|---|
| B0 ✓ | Boştaki adanın camı | Berrak: galerideki adanın, yani düğmelerin camı; büyüdükçe buzluya döner (2026-12-23). Yan adacıklar iki adada da aynı (32 px daire, 10 px boşluk), öyle kalır. |
| B1a ✓ | Ortak çekirdek kütüphanede | Adanın hareketi, şekilleri ve camı `agentwm-ui`'de dışarıdan da kullanılabiliyor; galerideki ada aynı. |
| B1b ✓ | Durgun hâl, not ve hata | Bitti (d93a099). Boşta berrak düğme, hover ve basma yalnız kullanıcının faresiyle. |
| B1c ✓ | Denetçinin bulduğu kusurlar | Bitti (2266de2, e217ac5). "!" renk atlamıyor; yalnız kullanıcının kendi bırakması basışı bitiriyor. |
| B1d ✓ | Basılı camda okunur yazı | Bitti (d4e570a). Koyu temada en düşük kontrast 4,58:1 (önce 1,22). |
| A2e ✓ | Alt-Tab hız testinin ölçüsü | Bitti (6277ebb). Test, geçen yenilemeyi Alt-Tab'ın kullandığı saatten sayıyor. |
| A7 ✓ | Hızlı kart kontrolü | Bitti (a4a2c3f). Yalnız belge 3 sn, arayüz dosyası 40 sn, `island.rs` 81 sn, ortak cam ve tam kontrol yaklaşık 132 sn. |
| A8 ✓ | En yavaş testler | Bitti (e88f61c). Yavaş 20 test 495 → 303 sn, tam kontrol yaklaşık 130 → 100 sn, `island.rs` 81 → 56 sn. Kalanı çoğunlukla gerçek bekleme; daha kısası testlerde hızlı akan bir saat ister. |
| A9 ✓ | İki titrek test | Bitti (ff59d21). Galeri saat göstermeyen sayfada da her yeni dakikada bir kare çiziyordu; artık yalnız gösterdiği saat değişince çiziyor. |
| A10 ✓ | Pencere en küçük boyutunun altına iniyor | Bitti (cb96af2). Dwindle iç içe bölmelerde boyut istemeyen pencereyi 0 px sayıyordu; en az 1 px sayılıyor. |
| B2a ✓ | İzin sorusu ve devredilen adımın listesi | Bitti (9f0a832). Satırlar kütüphane listesiyle piksel piksel aynı. |
| B2b ✓ | İzin sorusunun tuşları ve boşa kareler | Bitti (131b33f, 9ebb711). Fare çıktıktan sonra ilk ok ya da Enter yalnız satırı gösterir; ajan beklerken 0 kare. |
| B2c ✓ | Okunur yardımcı yazı | Bitti (b3cd935). En düşük kontrast 1,86 → 4,5 ve üstü; ana yazıdan soluk kalıyor. |
| B2d ✓ | Sahipsiz soru kendiliğinden gitsin | Bitti (6f2ba10). Süre dolunca tek zamanlayıcı soruyu kaldırır; geç cevap izin vermez, sıradaki soruya da geçmez. |
| B3a ✓ | Ekran paylaşımı yan adacıkta | Bitti (53e17cb, 4d0ae1f). Ada içeriğini korur, kırmızı nokta her ekranda sağdaki yan adacıkta; paylaşanın adı artık yazmıyor. |
| B3c ✓ | Ada geçişte boş kalmasın | Bitti (6616987). Sahibinin kararı (2026-12-23): yeni içerik daha erken belirir. Şimdi soru kapanırken 41 kare (yaklaşık 0,3 sn) boş cam; hedef 0, iki yazı üst üste okunmaz. Galeride de aynı (`IslandMotion`). |
| B3d ✓ | Sahipsiz devredilen adım kalksın | Bitti (0d97132). Sahibinin kararı (2026-12-23): ajan 30 sn hiç sormazsa adım kendiliğinden kalkar; soran ajanın adımı hiç kesilmez. |
| S1 ✓ | Evet yalnız sorulan şeye | Bitti (aed634d). Denetim bulgusu, kritik: cevaplanan sorunun numarasıyla ajan başka bir istek yaptırabiliyor; "10 dakika" ve üstünde numara 120 sn her şeye açık kalıyor, izin geri alınsa da. Numara yalnız sorulan izin için geçer, geri alınca düşer. |
| S2 ✓ | Soruyu yalnız bilerek basılan tuş cevaplar | Bitti (8a41795). Denetim bulgusu: Mod+4 "Her zaman" diyor; Mod+Esc ajanları durdurmuyor, yalnız "Hayır" diyor; kararmış ekranı uyandıran tuş görünmeyen soruyu cevaplıyor. |
| S3 ✓ | Soru altından çıkan adım ve yer değiştiren soru | Bitti (27ef8cf, 3d87c06). Denetim bulgusu: sorunun altından gelen adıma yanlış tıklama "Yaptım" sayılabiliyor; izinli ajan, soru açıkken odağı değiştirip soruyu başka ekrana taşıyabiliyor. |
| S4 ✓ | İzin yalnız o pencereye | Bitti (8762a31). Pencere resmi tek başına çiziliyor; girdi üstteki pencereye gidemiyor. |
| S6 ✓ | Yazı yazarken yanlışlıkla cevap yok | Bitti (66d64d9). Yeniden denetim: yazmayı sürdürmek 0,6 sn'yi yeniden başlatır; AltGr'li rakam, duran fare ve ekran değişimi cevap sayılmaz. |
| S7 ✓ | Ajanın tuşları kullanıcınınkine karışmaz | Bitti (421b21d). Yeniden denetim: ajanın basılı bıraktığı Ctrl soruyu ve durdurma tuşunu kilitliyor. |
| S8 ✓ | Adım açıkken odak oynamaz | Bitti (f7076b2). İzinli ajan, devredilen adım açıkken başka pencereyi öne getiremez; devralma sırasında adımın cevabı kaybolmaz. |
| S9 ✓ | Hayır denen istek 5 dk sorulmaz | Bitti (fa98af2). Sahibinin kararı (2026-12-23): aynı ajanın aynı isteği 5 dakika ekrana gelmeden reddedilir. |
| S10 ✓ | Evet boşa harcanmaz | Bitti (06841ad). Gerçekleşmeyen istek "Bir kez"i harcamaz, izin yine tek kullanımlık; soru ya da adım açıkken ajan pencere kapatamaz. |
| S11 ✓ | Son denetimin küçük bulguları | Bitti (2f83f80, b6c935b). "Bir kez" yalnız sorulan işe; ajanın kendi programı kullanıcının klavyesini alamaz; tıklama kullanıcının tuttuğu tuşla karışmaz; reddedilen girdi odağı oynatmaz. |
| S12 ✓ | Yazarken çıkan soru önce ok ya da fare ister | Bitti (bfaf36e). Sahibinin kararı (2026-12-24): yazı yazılırken çıkan ya da üstüne yazı yazılan soruda Enter ve rakamlar, ancak bir ok tuşundan ya da fare satıra geldikten sonra cevaplar. Esc her zaman "Hayır". |
| B3b ✓ | Adanın eski kodunun silinmesi | Bitti (6108b6b, df94a1e). Kütüphaneye taşınan işin compositor'da kalan kopyası yok; `src/island.rs` ve `tests/headless/island.rs` 1.500 satırın altında; davranış aynı. |

### Sahibinin denemesinden gelenler (2026-12-24), C1'den önce

| Kart | İş | Bitti sayılır |
|---|---|---|
| D1 ✓ | Adanın arkasındaki pencere etkilenmesin | Bitti (2a84d61). Fare hareketi, tekerlek ve dokunmatik hareketleri açık adadan arkadaki pencereye geçmiyor. |
| D2 ✓ | Görünüm seçenekleri | Bitti (2026-12-24), sahibi resimlerden seçti: seçilen satır yarı saydam (koyu %20 beyaz, açık %14 siyah); paneller tek cam, %78 dolgu (macOS dosya menüsü gibi); kapanışta başlık küçülmenin son %20'sinde; kenarda alttaki parlama yok, dururken %15 ince ışık, fareyi izleyen %34 parıltı, yakın gölge. |
| D3a ✓ | Bütün panellere tek cam | Bitti (a94779e). Ada, Alt-Tab, menüler, açılır paneller; yazılar en az 4,5:1. |
| D3b ✓ | Yarı saydam seçim ve kapanış geçişi | Bitti (b6053d7, 616fedc, a144eab). Seçim yumuşak dolgu, soluk açıklamalar en az 4,5:1, başlık küçülmenin sonunda. |
| D3c ✓ | Panel kenarı | Bitti (f5a097e, 5f1d029). Seçilen kenar bütün panellerde; durgunken kare yok; ajanın faresi parıltı üretmez. Bağımsız denetimin üç bulgusu (paylaşırken titreyen parıltı, geç duran cam, iki şeritli gölge) kapandı. |
| D4 ✓ | Çalışma alanları geçişte üst üste binmesin | Bitti (067a1fd). Her alan geçiş boyunca kendi ekranının sınırında kesiliyor; kaydırmayla ve tuşla, iki yönde. |

## C. Shell parçaları

Her parça üç adım: tasarımı sahibiyle kararlaştır **?**, eksik bileşeni kütüphaneye ve galeriye ekle, sonra shell'e bağla ve yerini aldığı dış aracı Config'ten çıkar.

| Sıra | Parça | Yerini aldığı |
|---|---|---|
| C1 | Sağ üstte tarih ve saat adası | — |
| C2 | Bildirim sunucusu ve bildirim merkezi | swaync |
| C3 | Başlatıcı (arama paletiyle) | — |
| C4 | Hızlı ayarlar: ağ, Bluetooth, ses, parlaklık, pil | — |
| C5 | Ses ve parlaklık göstergesi (OSD) | — |
| C6 | Medya denetimi | — |
| C7 | Kilit ekranı, boşta kalma, oturum menüsü | hypridle ve kilit aracı |
| C8 | Yetki (polkit) penceresi | polkit ajanı |

**Aşama 7'nin kabulü:** oturum dış shell aracı olmadan açılıyor ve sahibi görünümü onaylıyor.

## Sonraki aşamalar

Sırası gelince kartlara bölünür.

- **Aşama 8, görsellik:** genel bakış (overview), üç parmakla çalışma alanı değiştirme **?**, pencere ve düzen animasyonlarının cilası, pencerelerin arkasında canlı bulanıklık, VRR ve oyun performansı.
- **Aşama 9, ajan yalıtımı (isteğe bağlı, varsayılan kapalı):** ajanı ayrı hesapta ya da sandbox'ta çalıştırma, dosya ve pano erişimini gerçekten sınırlama.
- **Aşama 10, masaüstü ve yayın:** ayarlar uygulaması, oturum geri yükleme, dahili Xwayland karşılaştırması, gerçek monitörde çoklu ekran, kalıcı ad, belgeler, nixpkgs paketi.

## Bekleyen küçük işler

Bir karta denk gelince yapılır; kendi başına iş açılmaz.

- Başsız ekranda ölçek 2'de duvar kâğıdı iki kat büyük çiziliyor gibi (HiDPI hatası olabilir).
- Ayar hatası iletisinde uzun yol kelime ortasından bölünüyor.
- Dialog, popover ve slide sayfaları kare başına hâlâ 3 ms'nin üstünde (p95).
- Renkli (mavi) düğme basılıyken beyaz yazısının altında soluyor; açık temada tamamen saydam cam da koyu ya da renkli sayfada öyle. Berrak düğmenin sınırı (`theme::lit_max`) bunlara uygulanmadı; önce sahibine sorulur.
- İzin sorusunda tam işlemi gösteren "Şimdi: …" satırı: sahibi şimdilik vazgeçti (2026-12-24), kısa açıklama yeterli. Hazır hâli yerel `s13` dalında (b67b239). Oradan görünüşü değiştirmeden alınabilecekler: ajanın gerekçesindeki satır sonları ve görünmez karakterler temizlenir, kesilen yazı "…" ile belli olur.
- Paylaşım noktası adada 8 px, kütüphanede 10 px; "!" de iki yerde farklı **?**.
- `UserOp::A11y` ajana oturumun erişilebilirlik yolunu veriyor ve tek pencereyle sınırı yalnız MCP sunucusu koyuyor (Aşama 9 ile birlikte).
- Adı olmayan programların (app id'siz) hepsi izinlerde "?" altında toplanıyor.
- Hayır denen bir ajan başka bir izni hemen sorabilir ve adım devretmenin tekrar sınırı yok; rahatsız ederse ele alınır.
- `tests/headless/island.rs` 1.500 satır sınırına yakın; sıradaki ekleme bölerek yapılır.
