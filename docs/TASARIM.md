# agentwm tasarım rehberi

Bu dosya agentwm'in bütün arayüzünün kural kitabı: `agentwm-ui` kütüphanesi, shell ve compositor'ın kendi arayüzü (ada, izin sorusu, Alt-Tab). Yeni bir parça ya da değişiklik buna uyar. Burada olmayan bir tasarım kararı (yeni bileşen, yeni renk, yeni hareket) önce sahibine sorulur.

Kaynak: Apple'ın Human Interface Guidelines sayfaları (Materials, Layout, Accessibility, Buttons, Pointing devices, Focus and selection, Lists and tables, Menus, Typography, Motion), 2026-12-23'te okundu. "(bellekten)" yazanlar sayfalarda yazılı bulunmadı; WWDC25'in Liquid Glass anlatımlarından hatırlanıyor.

Sayıların hepsi tek bir yerde: `crates/agentwm-gfx/src/design.rs` (`agentwm_ui::design` ve `agentwm_ui::ts` olarak da açık). Renkler `crates/agentwm-gfx/src/theme.rs` içindeki `Tokens`'ta. Bileşenler kendi sayısını yazmaz, bunları kullanır.

## 1. Boşluk ızgarası

- Her iç boşluk, aralık ve kenar payı 4'ün katı: 4, 8, 12, 16, 20, 24, 32 (`design::space::{XS, S, M, L, XL, XXL, XXXL}`).
- Aynı rolün her yerde tek bir değeri var. Örnek: liste vurgusunun kabın kenarına uzaklığı her listede 8 (`LIST_INSET`), satır yazısının vurgunun kenarına uzaklığı 12.
- Dialog: yanlar ve üst 24, alt 16, düğmeler arası 12, başlıkla açıklama arası 8.

## 2. Köşeler: içten dışa eşmerkezli

- Bir kabın köşesi, içindeki satırın ya da denetimin köşesinden türetilir: **kap yarıçapı = iç yarıçap + aradaki boşluk** (`design::concentric(inner, inset)`). Böylece iki köşenin merkezi aynı olur, köşedeki boşluk kenardakiyle aynı görünür.
- Liste satırının vurgusu 16 yarıçaplı (`ROW_RADIUS`), kenardan 8 içeride; listeli her kap bu yüzden 24 (`LIST_RADIUS`): açılır seçim paneli, menüler, açıkken ada (kütüphanedeki ve compositor'daki), arama paleti.
- Popover: 40'lık kapsül düğmeleri 16 içeride → 20 + 16 = 36.
- Dialog: 48'lik kapsül düğmeleri 16 içeride → 24 + 16 = 40.
- Alt-Tab: panelin köşesi seçicinin köşesi ile seçicinin panel kenarına uzaklığının toplamı (64'lük simgede yaklaşık 35); simge küçülürse birlikte küçülür.
- Kapsül (yarıçap = yükseklik / 2) düğmeler, sekmeler ve kaydırıcılar olduğu gibi kalır.

## 3. Listeler ve vurgu

- Liste satırı 40 yüksek (`ROW_H`). Satırlar arasında boşluk yok (`ROW_GAP` = 0): isabet alanları birbirine değer, işaretçi satırdan satıra geçerken vurgu kaybolup gelmez (HIG, Pointing devices).
- Bir listede bir anda **tek** vurgu var. Klavye ile işaretçi aynı vurguyu taşır.
- Vurgu yeni satıra **hemen** geçer; satırlar arasında kaymaz, yaylanmaz (macOS menüleri ve listeleri gibi). Hiçbir an iki satırı kaplamaz.
- Vurgu kabın içinde kalır: satırın kendi yerine ve kabın kenarından 8 içerideki dikdörtgene kırpılır (`design::clip_highlight`). Açılış animasyonunda, satırlar yükselirken ve içerik değişirken (eski içerik solarken) de böyle. Solan eski içerik vurgu göstermez.
- İşaretçi listeden çıkınca vurgu 0,15 sn'de söner (`HIGHLIGHT_FADE`). Klavye (oklar) kullanılınca vurgu klavyenin satırında geri gelir; sönmüş vurgudan sonra ilk ok onu bulunduğu satırda gösterir, sonrakiler taşır.
- Renk satıra nasıl gelindiğine göre:
  - işaretçi: nötr `Tokens.highlight` (koyu görünümde beyaz %12, açıkta siyah %8), menüler dahil her yerde;
  - basılı satır: aynı renk bir basamak güçlü (alfa × 1,5, `Tokens::highlight_pressed`);
  - klavye (listenin başlangıç satırı dahil): nötr seçim (`Tokens.selection`, §10), yarı saydam yumuşak dolgu, hover'dan açıkça güçlü. Yazı kendi renginde kalır, kısayol ipucu tam yazı rengini alır. Hiçbir zaman renkli değil.
- Seçenek listesinde seçili olan kalın yazıyla gösterilir; vurgu seçim değildir.
- Her satırın hover, basılı ve (gerekirse) devre dışı hâli var. Devre dışı satır %40 opak ve vurgu almaz.

## 4. Yazı ölçeği (macOS)

HIG'in macOS tablosu. Bileşenler `text_style(ts::BODY, 500)` gibi adla seçer, sayı yazmaz.

| ad | boyut / satır | nerede |
|---|---|---|
| `LARGE_TITLE` | 26 / 32 | büyük başlık |
| `TITLE1` | 22 / 26 | sayfa başlığı |
| `TITLE2` | 17 / 22 | dialog başlığı, büyük düğme |
| `TITLE3` | 15 / 20 | popover başlığı, büyük düğme, arama alanı |
| `HEADLINE` | 13 / 16, kalın | vurgulu gövde |
| `BODY` | 13 / 16 | gövde: satırlar, etiketler, açıklamalar, orta boy düğme |
| `CALLOUT` | 12 / 15 | ikincil yazı, kısayol ipuçları, küçük düğme |
| `SUBHEADLINE` | 11 / 14 | ayrıntı, kod satırı |
| `FOOTNOTE`, `CAPTION` | 10 / 13 | en küçük (10'un altı yok) |

- Ağırlık (400, 500, 600, 700) role göre ayrı seçilir; boyut tablodan gelir.
- Eski boyutlar şöyle taşındı: 14 ve 15 → `BODY`, 13 → `CALLOUT`, 12 → `SUBHEADLINE`, 16 → `TITLE3`, 17 ve 18 → `TITLE2`, 20 → `TITLE1`, 24 → `LARGE_TITLE`. Düğme boyları: küçük `CALLOUT`, orta `BODY`, büyük `TITLE3`, en büyük `TITLE2`.
- **Display stilleri** (`text::DISPLAYS`): tablonun dışında, yalnız büyük rakamlar için (saat, sayaç, kartlardaki derece ve tarih); yazı için kullanılmaz.

| ad | boyut / satır | nerede |
|---|---|---|
| `DISPLAY_LARGE` | 72 / 86, 600 | en büyük saat |
| `DISPLAY` | 60 / 72, 600 | saat, sayaç |
| `DISPLAY_SMALL` | 44 / 44, 300 | kart rakamı (derece, tarih) |
| `DISPLAY_MINI` | 34 / 34, 600 | küçük kart rakamı |

## 5. Cam katmanları

- Liquid Glass içeriğin üstündeki ayrı bir **işlev katmanı**: bar, ada, açılır panel, dialog, Alt-Tab, düğme grubu kabı. İçerik camdan yapılmaz.
- **Bütün buzlu paneller tek cam** (sahibinin kararı, 2026-12-24): açık ada, Alt-Tab, menüler, seçim listeleri, popover, dialog. macOS'in Dosya menüsü gibi sakin: %78 dolgu, açıkta 0,945, koyuda 0,16 gri; bulanıklık 5; tema rengi yok, arkadaki ortalama renge hafifçe yaslanır. Okunurluk için yalnız arkadakinin açıklığı kısılır, tonu kalır. Yeni panel kendi sayısını seçmez, `Lens::as_panel` kullanır (`docs/LIQUIDGLASS.md` §9). Berrak cam (durgun ada, düğme, kaydırıcı, yan adacık, Alt-Tab seçicisi) ve kendi rengi olan cam bunun dışında.
- **Panellerin kenarı sakin** (sahibinin kararı, 2026-12-24): en dış pikselde her yanda eşit, %15 beyaz bir çizgi; altta parlama, çizgiyle dış hat arasında ayrı bir bant yok. Kullanıcının faresi kenara yaklaşınca çizgide onu izleyen bir parıltı belirir: en çok %34, en yakın noktadan 110 px'e doğru söner, düğme ışığı gibi yumuşak gelir ve gider. Dışarıda, geniş gölgenin üstüne, 8 px'te biten %20'lik yakın bir gölge biner. Düğmeler, kaydırıcı, durgun ada, yan adacıklar ve Alt-Tab seçicisi kendi ışığını korur. Sayılar tek yerde: `agentwm-gfx` `liquid/edge.rs`.
- **Camın içinde cam yok.** Cam bir kabın içindeki denetim (ör. adadaki mesajın × düğmesi) düz bir ikon düğmedir (`icon_button`): durgunken yalnız ikon, üzerine gelince yuvarlak soluk bir dolgu (`Tokens.highlight`), basınca bir basamak koyu (`highlight_pressed`). Cam içindeki vurgu ve seçim de dolgudur, ikinci bir cam değil.
- Kap kendisi bir düğmeyse (durgun ada), içeriği açıkken kabın kendi düğme hissi (şişme, ışık, basma) kapalı; yalnız içindeki denetimler tepki verir. Durgunken yine düğmedir.
- Clear (şeffaf) cam yalnız görsel olarak zengin bir arka planda; parlak zeminde okunurluk için koyu katman düşünülür.
- Camın maliyeti `docs/LIQUIDGLASS.md` §10'daki kurallara uyar: durgunken kopya, okuma ve yeniden çizim yok. Vurgu ya da yazı yalnızca bir şey değişince yeniden boyanır.

## 6. Kontrast ve boyut

- Metin ile zemini arasında en az **4,5:1**; 18 px ve üstü ya da kalın metinde en az **3:1** (`design::contrast`, `contrast_needed`). Açık ve koyu görünüm ayrı ayrı test edilir.
- **Basılı cam da okunur kalır:** koyu temada berrak düğmenin basma ışığı, altındaki sayfa ne olursa olsun yazıyla kontrast 4,5:1'in altına düşmeyecek kadar açılır; ışık ve şişme yine hissedilir (sahibinin kararı, 2026-12-23).
- **Yardımcı yazı da okunur:** kısayol ipucu ve açıklama gibi ikincil yazılar (`Tokens.text_secondary`) ana yazıdan soluk kalır ama altındaki camda 4,5:1'in altına düşmez; hover ve basılı satırda da (sahibinin kararı, 2026-12-23). Hover ve basılı satırın ipucu kendi rengini alır (`text_secondary_lit`); soluk açıklamalar (soru, hata, popover, dialog, bildirim, akordeon) `SECONDARY_DIM` (%80) ile, arama sonucunun açıklaması kısayol ipucunun rengiyle çizilir (2026-12-24). Devre dışı satır ve yer tutucu yazı soluk kalabilir.
- Denetim en az 20×20, tercihen 28×28 (macOS). İsabet alanı görünen şekilden büyük olabilir; komşu satırların isabet alanları bitişik.
- Çerçeveli denetimlerin çevresinde ~12, çerçevesizlerin görünen kenarında ~24 boşluk.

## 7. Hareket

- Hover ve basma geri bildirimi kısa (0,1–0,2 sn); vurgunun sönmesi 0,15 sn.
- Panellerin açılıp kapanması kitin yaylarıyla (`docs/LIQUIDGLASS.md`); vurgu bu yaylarla taşınmaz.
- Ada kapanırken pencere başlığı, ada neredeyse küçülmüşken gelir (yolun %80–98'i; `docs/LIQUIDGLASS.md` §11; 2026-12-24).
- Animasyonlar kapalıyken her şey hemen yerine oturur.

## 8. Yeni bileşen için kontrol listesi

1. Bütün boşluklar ızgarada mı?
2. Köşeler içten dışa eşmerkezli mi?
3. Bir kapta tek vurgu mu, kaptan taşmıyor mu, iki satırı kaplamıyor mu?
4. Hover, basılı, devre dışı ve klavye odağı hâlleri var mı?
5. Yazılar ölçekten mi, kontrast yeterli mi?
6. Camın içinde cam yok mu?
7. Token dışı bir sayı ya da renk yok mu? Yoksa ve gerekiyorsa sahibine sor.

## 9. Kararlar (L7'nin açık soruları)

Sahibinin cevaplarıyla:

- **Başlangıç satırı klavye seçimidir.** Bir liste açıldığında baştan seçili gelen satır (izin sorusunda "Bir kez", select/ada listelerinin ilk satırı, arama paletinin ilk sonucu) en baştan nötr seçim renginde görünür (§10) (`Highlight::on`). Fareyle gelinen vurgu yine nötr.
- **Seçili satırın yazısı değişmez** (2026-12-24): dolgu yarı saydam olduğundan yazı normal rengindedir, yalnız kısayol ipucu tam yazı rengine çıkar; kontrast ≥ 4,5:1.
- **compositor'ın adasında da hover var.** İzin sorusu ve ajan adımı listesinin satırları ve hata mesajındaki × fareyle üzerine gelince parlar, basınca bir ton güçlenir; öteki listeler gibi. Yalnız kullanıcının kendi faresi izlenir: ajanların imleçleri (kendi seat'leri) ve gerçek oturumda IPC ile gönderilen girdi hiçbir hover ya da basılı hâl üretmez (`may_grant` ile aynı kural). Tıklamayla izin verme kuralı değişmedi. Hover yalnız üzerindeki satır değişince çizim ister; dururken hiçbir şey yeniden çizilmez (`docs/LIQUIDGLASS.md` §10).
- **Alt-Tab seçicisi kayar**, ama aşmadan: kritik sönümlü yay (`SELECT_SLIDE`), hedef simgeyi hiç geçmez ve ilk/son simgenin dışına, panelin kenarına taşmaz.
- **Arama paletinin köşesi**: kapalıyken kapsül (yarıçap = yükseklik / 2); sonuçlar açılıp büyüyünce öteki listeler gibi eşmerkezli, `ROW_RADIUS + LIST_INSET` = 24 (`Field::corner`).
- **Büyük rakam boyutları** §4'teki display stilleri: 72, 60, 44, 34 (`text::DISPLAYS`), yalnız rakamlar için.
- **Seçim rengi nötr** (§10). Duvar kağıdından accent fikri bırakıldı.

## 10. Seçim rengi: nötr

- Arayüzde seçim hiçbir zaman renkli değildir; accent rengi seçimde kullanılmaz.
- Klavyeyle seçilen satır (listenin başlangıç satırı dahil) yarı saydam, nötr bir dolgudur (`Tokens.selection`; sahibinin kararı, 2026-12-24: beyaza ya da siyaha yakın opak dolgu garip duruyordu):
  - koyu görünüm: beyaz %20;
  - açık görünüm: siyah %14.
- Satırın yazısı normal yazı renginde (`Tokens.text`, sayfaya göre kaymaz; silme satırı kırmızı kalır); kısayol ipucu da tam yazı rengini alır, çünkü ikincil renk bu dolguda 4,5:1'in altına düşüyordu.
- Yazı ve ipucu her sayfada en az 4,5:1; dolgu hover'dan açıkça güçlüdür (testle korunur).
- Duvar kağıdından accent çıkarma kaldırıldı. Kullanıcının `theme.accent`'i yalnız L7'den önceki yerlerinde kalır: odaklı pencerenin çerçevesi, yapışma önizlemesi, camın accent tonu.
