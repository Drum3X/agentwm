# agentwm: yeni başlangıç

Yazıldı: 2026-12-24. Yeni sohbette **ilk ve tek** okunacak belge bu. Yeni kurallar ve yeni plan yazılınca silinir.

Bu dönem bitene kadar `AGENTS.md`'nin "How work runs" bölümü, `docs/ROADMAP.md`, `docs/TASARIM.md`, `docs/LIQUIDGLASS.md` ve `docs/DENEME.md` **geçerli değildir**. Eski tasarım kararları kendiliğinden devam etmez.

## 1. Neden

Sahibinin sözleriyle: shell'i ve arayüzü beğenmedi, tasarım tam oturmadı, compositor hâlâ hatalı. Alt ajanlar ve aşırı testler her isteği çok yavaşlatıyor, proje ilerlemiyor gibi hissettiriyor.

Ölçümler bunu doğruluyor:

- 103.000 satır Rust var. Yaklaşık 59.000'i arayüz, cam ve onların testleri. Buna karşılık shell'de saat, bildirim, başlatıcı ya da hızlı ayar yok.
- Camın ve tasarımın temeli 12 günde dört kez değişti: Apple videosu, bilalgursen kiti, rust-glass, macOS Tahoe. Her değişimde önceki iş yeniden yapıldı.
- 23–24 Aralık'ta 100 commit atıldı, 42'si belgeydi. Yeni bir shell parçası çıkmadı.
- Beş görünüm geri bildirimi ve bir hata (D1–D4) yaklaşık 3 saat aktif çalışma tuttu.

Çıkan dersler:

1. Bütün bir ekran tasarlanıp onaylanmadan bileşen yazıldı. Tasarım, kod bittikten sonra tartışıldı.
2. Hiçbir ekranın kullanmadığı bileşenler taşındı (tarih makarası, kaydırarak onaylama, sweep).
3. Küçük bir ayar bile kart, alt ajan, denetçi, kontrol, belge ve kurulumdan geçti.
4. İzin sorusunun kenar durumlarına günler gitti. Çoğu gerçek açıktı, ama kurallar da gereğinden karmaşıklaştı.

## 2. Kesinleşen kararlar (2026-12-24, sahibi)

| Konu | Karar |
|---|---|
| Kod | Arayüz sıfırdan yazılacak: cam, `agentwm-gfx`, `agentwm-text`, `agentwm-ui`, `agentwm-shell`, ada ve Alt-Tab'ın görünümü. Eskisi git'te etiketle saklanır. |
| Compositor | Yalnız hata düzeltilmeyecek, **baştan ele alınacak**. Ne istediğini sahibi ayrıca yazacak. Yazmadan compositor'a dokunulmaz. |
| Shell aracı | Yine kendi kütüphanemiz. Quickshell önerildi, seçilmedi. |
| Tasarım dili | **Yeni bir tasarım dili** oluşturulacak ve her yerde o kullanılacak: shell, izin sorusu, Alt-Tab, bildirimler, kilit ekranı, ileride ayarlar uygulaması. Eskisinin devamı değil. |
| Tasarım yolu | Tasarım **önce webde** yapılır, orada onaylanır, **sonra shell'e geçirilir**. |
| Çalışma | Yalın: kodu ana oturum yazar, yalnız değişen yerin testi koşar. Alt ajan yalnız **büyük ve birbirinden bağımsız** işlerde. |
| Sohbet | Yeni bir sohbette, eski bağlam olmadan devam edilecek. |

"Rebase" burada projeyi baştan ele almak demek. Git geçmişi yeniden yazılmaz, zorla push yapılmaz.

## 3. Yeni sohbette sıra

Her adım sahibinin onayıyla biter. 1–4 arasında webdeki tasarım dışında kod yazılmaz.

1. **Compositor'ı dinle.** Sahibi isteklerini ve gördüğü hataları yazar. Eksik kalanlar 5. bölümdeki sorularla tamamlanır.
2. **İstekleri ele.** 4. bölümdeki listede her satır için: kalsın, değişsin ya da gitsin.
3. **Tasarımı webde oturt.** 6. bölümdeki yolla: önce yeni tasarım dili, sonra bütün ekranlar.
4. **Kuralları ve belgeleri yaz.** 7. ve 8. bölümdeki taslaklardan.
5. **Eskiyi kaldır.** Önce `eski-arayuz` etiketi, sonra silme. Günlük masaüstü bozulmasın diye kurulu sürüm, yeni hâl kullanılabilir olana kadar değişmez.
6. **Compositor**, sonra **shell**, parça parça.

5. adımda unutulmaması gerekenler:

- İzin sorusu, hata bildirimi ve Alt-Tab bugün silinecek kütüphaneyle çiziliyor. Silmeden önce sade birer karşılıkları olmalı.
- `agentwm-config` de `agentwm-gfx`'e bağlı.
- `~/Config` oturumda `agentwm-shell`'i başlatıyor (`startup`).
- İzin güvenliğinin testleri (`permissions`, `question_keys`, `refusals`, `tickets`, `agent_keys`) görünümden bağımsız hâle getirilip korunur.

## 4. Bugüne kadarki istekler

Hepsi yeniden değerlendirilecek. "Durum" bugünkü kodu anlatır.

### Pencere yönetimi

| İstek | Durum |
|---|---|
| Altı düzen: scrolling, strip, master, dwindle, monocle, floating | Var. Altısı da gerçekten kullanılıyor mu? |
| Ekran başına, dinamik çalışma alanları | Var |
| Yüzen pencere ve imleç davranışı Hyprland gibi | Kısmen, hatalar sürüyor |
| Her işe tek kısayol, düzen değiştirme Mod+N | Var |
| Master yığını sığmazsa yan yana sütunlar | Var |
| Dört parmakla çalışma alanı, üç parmakla sütun kaydırma | Var |
| Pencere animasyonları, yuvarlak köşe, gölge, saydamlık | Var |
| Genel bakış (overview) | Yok |
| Canlı pencere bulanıklığı, VRR, oyun performansı | Yok ya da ölçülmedi |
| Dakikada bir değişen duvar kağıdı | Var |

### Ajanlar

| İstek | Durum |
|---|---|
| Ajanın kendi ekranı, faresi ve klavyesi | Var |
| Kullanıcının pencerelerine yalnız izinle erişim | Var |
| İzin süreleri: bir kez, 10 dakika, oturum, her zaman | Var |
| "Hayır" denen istek 5 dakika sorulmaz | Var |
| Yazı yazarken çıkan soruda önce ok ya da fare | Var. Deneme sonucu gelmedi |
| Durdurma tuşu, işlem kaydı, canlı önizleme | Var |
| Adım devretme (`hand_over`) | Var |
| Ajanı ayrı hesapta yalıtma | Yok |

### Arayüz ve shell

| İstek | Durum |
|---|---|
| Tek tasarım dili, dış araç yok, az bağımlılık | Hedef |
| Liquid glass görünümü | Yapıldı, beğenilmedi |
| Üst ortada ada: pencere adı, izin, hata, paylaşım noktası | Yapıldı, beğenilmedi |
| Sağ üstte tarih ve saat | Yok |
| Bildirimler ve bildirim merkezi | Yok, swaync kullanılıyor |
| Başlatıcı | Yok, fuzzel kullanılıyor |
| Ağ, Bluetooth, ses, parlaklık, pil | Yok |
| Ses ve parlaklık göstergesi, medya denetimi | Yok |
| Kilit ekranı, boşta kalma, oturum menüsü | Yok, hyprlock ve hypridle kullanılıyor |
| Yetki (polkit) penceresi | Yok, dış araç kullanılıyor |
| Açık ve koyu tema, okunur yazı (en az 4,5:1) | Var |
| Ayarlar uygulaması | Yok |

### Sahibinin tasarımda söyledikleri

Yeni tasarımda da büyük olasılıkla geçerli, ama teyit edilecek:

- Tint çok az olmalı. Paneller macOS Tahoe'nun dosya menüsü gibi sakin olmalı.
- Büyük alanlarda tam cam yanlış geliyor.
- Seçili satır bembeyaz ya da simsiyah olmasın.
- Kenarda geniş parlama, ayrı ince bant ya da yamuk şekil olmasın.
- Hareketler birbirini beklesin: yazı, kutu küçülmeden gelmesin.
- Referans gerçek görüntüden alınsın, hafızadan değil.
- Tasarım kararını ajan tek başına vermesin.

## 5. Yazılması unutulmuş olabilecekler

Hepsine şimdi cevap gerekmez. Kalın olanlar mimariyi etkiler, önce onlar sorulur.

**Compositor**

- **Bugün en çok hangi hatalar rahatsız ediyor?** Pencere açılışı, odak, sürükleme, çalışma alanı, tam ekran, belirli bir program?
- **"Baştan" ne demek: davranış mı, kod mu, ikisi de mi?**
- **Altı düzenin hangileri kalacak?** Az düzen, az hata demek.
- **Harici ekran kullanılıyor mu?** Hiç gerçek monitörle denenmedi.
- **Bu masaüstünde oyun oynanacak mı?** VRR, gecikme ve NVIDIA buna bağlı.
- Uyku ve kapak, pil ömrü, ekran kaydı (OBS), ölçekleme, dokunmatik yüzey ve fare hissi, oturumu geri yükleme.
- Bilinen küçük şüpheler: ölçek 2'de duvar kağıdı iki kat büyük olabilir; boşta işlemci kullanımı ölçülmedi; paylaşırken ada her görüntüde yeniden çiziliyor.

**Ajanlar**

- **Ajan özelliklerinden hangileri gerçekten kullanılıyor?** Kullanılmayan her araç bakım demek.
- **İzin sistemi sadeleşsin mi?** Süre seçenekleri ve tuş kuralları azaltılabilir. Ajanın kendine izin verememesi pazarlık dışı.

**Shell**

- **Günlük kullanımda ilk eksikliği hissedilen üç parça hangisi?**
- **Ada fikri kalsın mı, yoksa normal bir üst çubuk mu?**
- **Cam kalsın mı, sade yarı saydam panel yeter mi?** En pahalı parça camdı.
- Sistem tepsisi, pano geçmişi, gece ışığı, ekran görüntüsü aracı, ekran kaydı düğmesi, klavye düzeni göstergesi (tr/us), pil uyarısı, rahatsız etme, takvim, güç profili, ekran ayarı, emoji seçici.
- Arayüz dili: Türkçe, İngilizce ya da ikisi.
- Diğer programların (GTK, Qt) görünümü, giriş ekranı (GDM).

**Proje**

- **Hedef ne: yalnız sahibinin masaüstü mü, başkaları da kullanacak mı?** İkincisi belge, ayar ve kararlılık yükü getirir.
- Kalıcı ad.

## 6. Tasarım bu kez nasıl yürüyecek

Kesin olan: yeni tasarım dili, önce web, sonra shell. Adımların ayrıntısı öneridir.

1. **Referans.** Sahibi beğendiği 5–10 gerçek görüntü seçer. Ajan aday bulur.
2. **Tasarım dili, webde.** Tek sayfada temel: renkler (açık ve koyu), yazı, boşluk, köşe, yüzey ve gölge, simgeler, hareket, durumlar (üstüne gelme, basma, seçili, kapalı). Sahibi önce bunu onaylar.
3. **Ekranlar, webde.** Aynı dille bütün masaüstü: üst çubuk, başlatıcı, bildirim, hızlı ayarlar, izin sorusu, Alt-Tab, kilit ekranı. Tıklanabilir ve hareketli, gerçek bir duvar kağıdı ve pencerelerin üstünde. Değişiklik saniyeler sürer.
4. **Sabitleme.** Onaylanan ölçüler tek bir dosyada durur, web de shell de oradan okur. Böylece ikisi ayrışmaz.
5. **Shell'e geçiş.** Parça parça. Her parça, kullandığı bileşenlerle birlikte yazılır ve webdeki hâliyle yan yana gösterilir.

Kurallar:

- Tasarım değişikliği önce webde yapılır, sonra shell'e geçer. Shell'de ayrıca tasarım yapılmaz.
- Webde yalnız kendi çizim kodumuzun ucuza yapabileceği şeyler kullanılır. Pahalı ya da belirsiz bir efekt (örneğin canlı cam), onaylanmadan önce shell'de küçük bir denemeyle doğrulanır.
- Eşleşme ölçülerle sağlanır: aynı renk, boşluk, köşe ve yay değerleri. Tarayıcı ile shell'i piksel piksel karşılaştırmak yok, yazı kenarları zaten farklı çizilir.
- Hazır bir kiti birebir taşımak yok.
- Kütüphaneye yalnız onaylı ekranların kullandığı bileşenler girer.
- Shell oturum kapatmadan yeniden başlatılabilir kalır.

Kendi kütüphanemiz en yavaş kısımdı, bu kurallar onu dizginlemek için. İlk shell parçası bu yolla da uzarsa araç kararı sahibine yeniden sorulur.

## 7. Yeni kuralların taslağı

`AGENTS.md` 40 satırı geçmez.

- **İş akışı:** istek, kod, ilgili test, commit, kurulum. Kart, denetçi ve ara rapor yok.
- **Alt ajan:** yalnız büyük ve dosyaları çakışmayan işlerde.
- **Test:** değişen yerin testi. Bütün testler yalnız izin ve girdi güvenliği değişince ve sürüm işaretlenince.
- **Yeni test:** gerçek bir hata ya da güvenlik kuralı için. Görünüm için piksel testi yazılmaz.
- **Süre:** küçük bir düzeltmenin kontrolü 1 dakikayı geçmez. Geçiyorsa kontrol kısaltılır.
- **Aynı sorunda iki başarısız deneme:** dur, sahibine anlat.
- **Compositor değişikliği:** kurulumdan önce iç içe pencerede denenir. Oturumu yeniden açmak son adımdır.
- **Belge:** yalnız karar ya da plan değişince.
- **Değişmeyenler:** ajan kendine izin veremez; çalışan oturuma ve gerçek ayarlara dokunulmaz; zorla push yok; alınan kodun kaynağı yazılır; tasarım sahibine sorulur.

Teyit edilecek: istek bitince sormadan kurma kuralı aynen kalsın mı?

## 8. Belgelerin yeni hâli (öneri)

| Dosya | İçinde | Sınır |
|---|---|---|
| `AGENTS.md` | Kurallar | 40 satır |
| `docs/PLAN.md` | Şimdi, sırada, sonra ve hata listesi | 1 sayfa |
| `docs/TASARIM.md` | Tasarım dilinin kuralları; ölçüler webin ve shell'in okuduğu dosyada | 1–2 sayfa |
| `docs/MIMARI.md` | Yapı, ajan API'si, güvenlik sınırı | 2 sayfa |

`ROADMAP.md`, `LIQUIDGLASS.md`, `DENEME.md`, `docs/research/` ve `docs/arsiv/` kalkar. Geçmişleri git'te durur.

## 9. Kaldığımız yer

- Kurulu ve çalışan sürüm: `086812a`. Bütün testleri geçti.
- Bekleyen eski iş yok. C1 (tarih ve saat adası) ve eski planın kalanı iptal.
- Yerel `s13` dalında kullanılmayan bir deneme var (izin sorusunda "Şimdi: …" satırı). Silmeden önce sorulur.
- `target/` 31 GB yer tutuyor. Eski arayüz kalkınca temizlenebilir. İçindeki `karsilastirma/` klasöründe tasarım resimleri var, önce ona bakılır.
