# agentwm: plan

Bu dosya yalnız **nerede olduğumuzu ve sıradaki işleri** tutar. Mimari ve kalıcı kararlar [MIMARI.md](MIMARI.md)'de, arayüz kuralları [TASARIM.md](TASARIM.md)'de, cam [LIQUIDGLASS.md](LIQUIDGLASS.md)'de, bekleyen elle denemeler [DENEME.md](DENEME.md)'de. Eski plan ve geçmiş [arsiv/](arsiv/) altında.

## Hedef

1. Günlük kullanılan, görsel olarak diğerlerinden üstün bir tiling pencere yöneticisi.
2. Ajanların birinci sınıf kullanıcı olduğu bir masaüstü: insanın yapabildiğini ajan yapısal bir API ile yapabilir, ajanın yaptığını insan görebilir ve durdurabilir.
3. Kendi shell'iyle tam bir masaüstü ortamı, tek tasarım diliyle.

## Durum (2026-12-23)

- **Bitti ve onaylandı:** Aşama 0–6 (pencere yöneticisi, ajan API'si, izinler, gerçek oturum, ajan araçları).
- **Aşama 7 (kendi shell'imiz) sürüyor.** Cam motoru, metin, shell protokolü, bileşen kütüphanesi (Button'dan Sweep'e ve Island'a), tek tema sistemi, camlı Alt-Tab, compositor adası ve tasarım rehberi (L7c) bitti; L7c sahibinin denemesini bekliyor.
- **Kalan:** aşağıdaki A, B ve C bölümleri.

## Nasıl çalışıyoruz

Kurallar [AGENTS.md](../AGENTS.md)'de. Özet:

1. İş **kart** olarak yürür: tek sonucu olan, 15–30 dakikada bitecek, tek commit'lik parça. Daha büyükse bölünür.
2. Aynı anda **bir işçi** çalışır; yalnız ilgili testleri koşar, commit atar, rapor verir.
3. **Tam kontrolü** (`scripts/check`) ve **kurulumu** (`scripts/install`) ana oturum başlatır; işçi beklemez.
4. Görünen işlere, kodu yazmamış bir **denetçi** ajan `TASARIM.md`'ye göre bakar.
5. Tasarım kararı gereken kart, sahibi cevap vermeden başlamaz (**?** ile işaretli).

## A. Sağlamlaştırma (şimdi)

Amaç: her kartın kontrolü hızlı ve güvenilir olsun.

| Kart | İş | Bitti sayılır |
|---|---|---|
| A1 | `scripts/check` ve `scripts/install` | Tek komut bütün kontrolleri koşuyor; sonuç tek satır, süreler ve hata çıktısı dosyada. Kurulum betiği Config'i güncelliyor, kuruyor, yalnız `flake.lock`'u commit'liyor. |
| A2 | Titrek testler | Bilinen titrek testlerin (Alt-Tab hızı ve sırası, köşeler, paylaşım etiketi, adanın kare testi) nedeni giderildi; tam kontrol art arda 5 kez temiz. |
| A3 | `headless.rs` (10.320 satır) konulara bölünür | Davranış ve test sayısı aynı, hiçbir dosya 1.500 satırı geçmiyor. |
| A4 | `agentwm-ui`'nin `paint.rs`, `step.rs`, `tests.rs` dosyaları bölünür | Çıkan pikseller aynı, testler aynı. |
| A5 | Boşa çizilen kareler | Soru ve bildirim açıkken hiçbir şey kıpırdamıyorsa kare çizilmiyor (şimdi saniyede 144). |
| A6 | Özelliksiz derleme | `--no-default-features` testleri derleniyor ve `scripts/check`'e giriyor. |

## B. Ada kütüphaneye taşınır

Compositor'ın elle çizilmiş adası (`island.rs`) kalkar, yerine `agentwm-ui`'nin `island` ve `select_list` bileşenleri gelir. Davranış [LIQUIDGLASS.md](LIQUIDGLASS.md) §11'de; güvenlik kuralı değişmez.

| Kart | İş | Bitti sayılır |
|---|---|---|
| B0 **?** | Kalan görünüm soruları | Durgun adanın camı (berrak ya da buzlu) ve yan adacık boyları sahibiyle kararlaştırıldı. |
| B1 | Durgun hâl, not ve hata | Üçü kütüphane bileşeniyle; ayrılan "!" ve yeniden açma çalışıyor. |
| B2 | İzin sorusu ve devredilen adım | Liste kütüphaneden; ajan girdisi testi aynen geçiyor. |
| B3 | Ekran paylaşımı ve eski kodun silinmesi | Kırmızı noktalı adacık; geçişte boş kare yok; eski çizim kodu yok. |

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
