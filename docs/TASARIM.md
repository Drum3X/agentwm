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
  - klavye: temanın accent rengi, düz dolgu, üstündeki yazı beyaz. Shell accent'i compositor'ın temasından alır (`Ui::set_accent`); verilmemişse kitin mavisi (`system_blue`).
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
- Tablonun dışında yalnızca büyük rakamlar var (saat, sayaç, kartlardaki derece ve tarih): `DISPLAY_LARGE` 72, `DISPLAY` 60, `DISPLAY_SMALL` 44, `DISPLAY_MINI` 34. Bunlar eski boylarında kaldı.

## 5. Cam katmanları

- Liquid Glass içeriğin üstündeki ayrı bir **işlev katmanı**: bar, ada, açılır panel, dialog, Alt-Tab, düğme grubu kabı. İçerik camdan yapılmaz.
- **Camın içinde cam yok.** Cam bir kabın içindeki denetim (ör. adadaki mesajın × düğmesi) düz bir ikon düğmedir (`icon_button`): durgunken yalnız ikon, üzerine gelince yuvarlak soluk bir dolgu (`Tokens.highlight`), basınca bir basamak koyu (`highlight_pressed`). Cam içindeki vurgu ve seçim de dolgudur, ikinci bir cam değil.
- Kap kendisi bir düğmeyse (durgun ada), içeriği açıkken kabın kendi düğme hissi (şişme, ışık, basma) kapalı; yalnız içindeki denetimler tepki verir. Durgunken yine düğmedir.
- Clear (şeffaf) cam yalnız görsel olarak zengin bir arka planda; parlak zeminde okunurluk için koyu katman düşünülür.
- Camın maliyeti `docs/LIQUIDGLASS.md` §10'daki kurallara uyar: durgunken kopya, okuma ve yeniden çizim yok. Vurgu ya da yazı yalnızca bir şey değişince yeniden boyanır.

## 6. Kontrast ve boyut

- Metin ile zemini arasında en az **4,5:1**; 18 px ve üstü ya da kalın metinde en az **3:1** (`design::contrast`, `contrast_needed`). Açık ve koyu görünüm ayrı ayrı test edilir.
- Denetim en az 20×20, tercihen 28×28 (macOS). İsabet alanı görünen şekilden büyük olabilir; komşu satırların isabet alanları bitişik.
- Çerçeveli denetimlerin çevresinde ~12, çerçevesizlerin görünen kenarında ~24 boşluk.

## 7. Hareket

- Hover ve basma geri bildirimi kısa (0,1–0,2 sn); vurgunun sönmesi 0,15 sn.
- Panellerin açılıp kapanması kitin yaylarıyla (`docs/LIQUIDGLASS.md`); vurgu bu yaylarla taşınmaz.
- Animasyonlar kapalıyken her şey hemen yerine oturur.

## 8. Yeni bileşen için kontrol listesi

1. Bütün boşluklar ızgarada mı?
2. Köşeler içten dışa eşmerkezli mi?
3. Bir kapta tek vurgu mu, kaptan taşmıyor mu, iki satırı kaplamıyor mu?
4. Hover, basılı, devre dışı ve klavye odağı hâlleri var mı?
5. Yazılar ölçekten mi, kontrast yeterli mi?
6. Camın içinde cam yok mu?
7. Token dışı bir sayı ya da renk yok mu? Yoksa ve gerekiyorsa sahibine sor.

## 9. Açık sorular

Henüz karar verilmemiş noktalar; şimdiki görünüş korunuyor:

- Listenin açılıştaki başlangıç vurgusu (ör. izin sorusunda "Bir kez") nötr renkte; oklar kullanılınca accent'e dönüyor.
- Klavye vurgusunda yazı beyaz; çok açık bir accent (ör. sarı) seçilirse beyaz yazının kontrastı düşer.
- compositor'ın adasında işaretçi hover'ı yok (yalnız tıklama ve tuşlar); bu yüzden oradaki × düğmesinin ve satırların hover/basılı hâli de yok.
- Alt-Tab seçicisi simgeler arasında kayarak geçiyor; bu bir liste değil, o yüzden §3'teki "hemen geçer" kuralı ona uygulanmadı.
- Arama paletinin köşesi alanın yüksekliğinin yarısı; 48'lik alanda 24 ile eşmerkezli, daha küçük boylarda değil.
