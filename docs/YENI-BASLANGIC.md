# agentwm: yeni başlangıç

Projeyi baştan ele alıyoruz. Bu belge kesinleşenleri ve konuşulacakları tutar. Konuşmalar bitince yerini yeni plana ve kurallara bırakır.

## Nasıl konuşuyoruz

Kararlar hızlı soru-cevapla değil, **uzun sohbetlerle ve tartışarak** çıkar. Şıklı soru kartı yok. Her seferinde tek konu açılır; ajan kendi fikrini, itirazını ve örneklerini söyler, isteğin arkasındaki nedeni anlamaya çalışır. Bir şey ancak sahibi "tamam, böyle olsun" deyince aşağıdaki listeye girer.

## Kesinleşenler

- Proje artık bir pencere yöneticisi değil, bir **masaüstü ortamı**. Compositor kendi shell'ine bağımlı. Tek başına kullanılma hedefi yok.
- **Compositor baştan ele alınacak**, yalnız hata düzeltilmeyecek.
- **Arayüz sıfırdan yazılacak**, yine kendi kütüphanemizle.
- **Yeni bir tasarım dili** oluşturulacak ve her yerde o kullanılacak.
- Tasarım **önce webde** yapılacak, sonra shell'e geçirilecek.
- **Ayar sistemi** masaüstü ortamına göre değişecek.
- Çalışma yalın olacak. Alt ajan yalnız büyük ve birbirinden bağımsız işlerde.

## Konuşulacaklar

Sıra bağlayıcı değil, sohbet nereye giderse. Sorular cevap listesi değil, konuyu açmak için.

1. **Bu masaüstü nasıl bir yer?** Kimin için, neyi diğerlerinden farklı? Bir günün içinde nasıl kullanılıyor? Bugünkü masaüstlerinde neyi seviyor, neye sinir oluyorsun? Adı ne olmalı?
2. **Pencereler.** Döşeme mi, serbest mi, ikisinin karışımı mı? Bugünkü altı düzen gerçekten işe yarıyor mu? Çalışma alanları, genel bakış, dokunmatik yüzey, harici ekran, oyun. Bugün en çok hangi hatalar rahatsız ediyor?
3. **Shell.** Ekranda sürekli ne durmalı, ne yalnız gerekince gelmeli? Ada fikri, üst çubuk, dock ya da hiçbiri. Bildirim, başlatıcı, hızlı ayarlar, kilit ekranı.
4. **Tasarım dili.** Hangi his? Hangi görüntüler? Sakin mi, canlı mı? Cam olacak mı? Hareketin karakteri nasıl?
5. **Ayarlar.** Neyi değiştirebilmek istiyorsun, neyi masaüstü kendisi doğru yapmalı? Ayarlar uygulaması ile Nix nasıl birlikte yaşar?
6. **Ajanlar.** Hâlâ projenin özü mü? Günlük hayatta ne yapıyorlar, ne yapsınlar? İzin sormak nasıl daha az yorucu olur?
7. **Çalışma biçimi.** Hangi kontroller gerçekten gerekli? Ne zaman kurulur? Hangi belgeler kalır?

Unutulmuş olabilecekler, yeri gelince: sistem tepsisi, pano geçmişi, ekran görüntüsü ve kaydı, klavye düzeni göstergesi, gece ışığı, pil ve uyku, medya denetimi, yetki penceresi, giriş ekranı, dosya yöneticisi gibi kendi uygulamalarımız, diğer programların görünümü, arayüz dili, erişilebilirlik.

## Bugünkü kod hakkında bilinmesi gerekenler

- Kurulu sürüm çalışıyor ve günlük kullanımda. Yenisi kullanılabilir olana kadar değişmez.
- Yaklaşık 103.000 satır Rust'ın 59.000'i arayüz, cam ve onların testleri; sıfırdan yazılacak olan kısım bu. Kalanı pencere düzenleri, ayarlar, ajan desteği ve compositor. Yapısı [MIMARI.md](MIMARI.md)'de.
- İzin sorusu, hata bildirimi ve Alt-Tab bugün bu arayüzle çiziliyor. Eskisi kalkmadan önce sade karşılıkları olmalı.
- Ayar dosyası (`~/.config/agentwm/config.toml`) Nix'in salt okunur deposundan geliyor; bir ayarlar uygulaması onu bugünkü hâliyle değiştiremez.
- Şu an dışarıdan kullanılanlar: swaync (bildirim), fuzzel (başlatıcı), hyprlock ve hypridle (kilit), polkit aracı.
- Eski hâlin tamamı git'te `eski-hali` etiketinde.

## Aynı hataya düşmemek için

- Tasarım, kod yazıldıktan sonra tartışıldı.
- Tasarımın temeli 12 günde dört kez değişti, her seferinde iş baştan yapıldı.
- Hiçbir ekranın kullanmadığı bileşenler taşındı.
- Küçük işler bile uzun kontrol ve belge adımlarından geçti.
