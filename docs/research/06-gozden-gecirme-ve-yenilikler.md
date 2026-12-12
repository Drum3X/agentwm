# Kod gözden geçirmesi, benzer projeler ve yeni özellik fikirleri (2026-12-11)

Kullanıcının isteğiyle, görünüm işlerinden sonra kod güvenlik ve mantık hataları için gözden geçirildi, benzer projelere bakıldı ve eklenebilecek özellikler araştırıldı.

## Bulunan ve düzeltilen hatalar

1. **IPC'den gelen sahte tuşlar izin sorusunu yanıtlayabiliyordu (güvenlik).** Kullanıcının her süreci IPC soketine tuş gönderebiliyor ve bu tuşlar gerçek klavyeyle aynı yoldan gidiyordu: ajanın izin sorusuna "3" (her zaman) denebiliyor, devredilen adım yanıtlanabiliyor, durdurma tuşuna yeniden basılarak ajanlar devam ettirilebiliyordu. Bir ajan bir komutu kendi süreç ağacının dışında çalıştırabilirse (örneğin `systemd-run --user agentwm msg key ...`) kullanıcı sayılıyordu. Artık gerçek oturumda (tty) IPC tuşları hiçbir şeye izin vermiyor; soru ekrandayken pencerelere de gitmiyor; durdurma ve devralma tuşları IPC'deki karşılıkları gibi yalnızca durduruyor ve devralıyor. İç içe ve headless çalıştırmada testler IPC'yi kullanıcının klavyesi yerine kullandığı için bunlar değişmedi. (a016b66)
2. **Ajanın ekran görüntüsü her dosyanın üstüne yazılabiliyordu (güvenlik).** Ajan görüntünün yazılacağı yolu kendisi veriyordu ve agentwm PNG'yi kullanıcının yetkisiyle o yola yazıyordu (`~/.bashrc` dahil). Ajanların istediği görüntüler artık yalnızca yeni bir dosyaya yazılıyor; MCP sunucusu zaten her seferinde yeni bir ad kullanıyor. (0e79252)
3. **Kurallardaki `opacity` denetlenmiyordu.** 0–1 dışındaki değerler kabul ediliyordu; testlerden biri bunu yakaladı. (9b3f7c1)
4. **Açılamayan duvar kağıdı her karede yeniden deneniyordu.** Her seferinde bir hata bildirimi çıkıyordu; artık ayar değişene kadar yalnızca bir kez deneniyor. (b2990e5)
5. **Kapanan pencereler animasyon boyunca köşelerini kaybediyordu.** Kare köşeler ve GTK'nin kendi gölgesi görünüyordu; şimdi kapanan pencere de yuvarlak ve kesilmiş çiziliyor. (a13354d)
6. **Gönderilmiş bir commit clippy hatası taşıyordu.** Kontrol komutu `grep | head` boru hattında çıkış kodunu yutuyordu; düzeltildi, commit artık yalnızca bütün kontroller geçince yapılıyor.

## Bilinen ama bilerek bırakılan sınırlar

- Soket kapısı süreç soy ağacına bakıyor. `systemd-run --user`, D-Bus etkinleştirmesi ya da kendini ayıran bir süreç ajanın ağacından çıkıp kullanıcı sayılabilir. Bu yolla artık izin verilemiyor (1. madde). Ama böyle bir süreç kullanıcının masaüstündeki eylemleri yine yapabilir: pencere kapatmak, düzen değiştirmek, program başlatmak. Yol haritasındaki 3.3 bunu kapsam dışı sayıyor (kaçmak için yazılmış programlar). Tam çözüm ajanı ayrı bir Unix hesabında ya da sandbox'ta (bubblewrap, systemd kullanıcı birimi ve cgroup) çalıştırmak; Windows'un ajan çalışma alanı da ajanlara ayrı hesap açıyor.
- Ajan, kullanıcının bir penceresinin erişilebilirlik ağacını okumak için izin aldığında kullanıcının D-Bus adresini öğreniyor. Claude Code gibi ajanlar zaten kullanıcının ortamında çalıştığı için bu yeni bir yetki değil. Ajan sandbox'a alınırsa bu yol daraltılmalı (yalnızca AT-SPI veriyolu).
- Panellerin arkasındaki bulanıklık ve imleç gizleme iç içe test edilemiyor. Test istemcisinin bir panel kipi olsaydı panel bulanıklığı otomatik sınanabilirdi.
- Bütün ekrana uygulanan shader yapılmadı. Her karede fazladan bir tam ekran geçişi gerektiriyor ve oyunlarda doğrudan taramayı kapatıyor.

## Benzer projeler

- **niri** (agentwm'in en yakın örneği): 25.11'de canlı önizlemeli Alt-Tab ve gerçek "maximize", 26.04'te bulanıklık, açılır menülerde bulanıklık ve saydamlık kuralları, ekran paylaşımlarını listeleyip durdurma (`niri msg casts`, `stop-cast`), işaretçiyi taşıma (pointer warping) ve ayar dosyasına başka dosya ekleme (include) geldi. agentwm'de bulanıklık var ama niri'ninki canlı (pencerelerin arkasını da bulanıklaştırıyor); agentwm'inki Hyprland'in xray yöntemi gibi yalnızca duvar kağıdını bulanıklaştırıyor ve pil için çok daha ucuz.
- **Windows'un ajan çalışma alanı** (deneme aşamasında): ajanlar ayrı bir Windows oturumunda, kendi hesaplarıyla, kullanıcıyla aynı anda çalışıyor. Her ajanın kendi izinleri var, izinler geri alınabiliyor, uygulamalar ihtiyaç duydukları en küçük yetkiyi bildiriyor. agentwm'in tasarımı (ajan başına ekran ve seat, kullanıcının penceresine izinle girme) buna çok yakın. Eksik olan ayrı hesap (yukarıdaki sınır) ve verilen izinleri görüp geri alma arayüzü.
- **Linux'ta ajan masaüstü araçları:** computer-use-linux (GNOME, KDE, Hyprland, COSMIC için tek MCP sunucusu; Codex Desktop'un Linux sürümünde var), kwin-mcp (ajanı görünmez ayrı bir KWin oturumunda çalıştırıyor), hypruse (Hyprland IPC), deskwright (görünmez ikinci GNOME oturumu). Hepsi mevcut bir compositor'ın üstüne eklenmiş araçlar; ajan için yazılmış bir compositor yok. agentwm'in farkı da bu: ajanın ekranı, seat'i ve izinleri compositor'ın içinde.

## Eklenebilecek yenilikçi özellikler (öneri, önem sırasıyla)

1. **Değişen bölgeleri bildiren ekran görüntüsü.** (Yapıldı: `screen_changes`, DENEME 5.21. Compositor'un damage bilgisi yerine iki görüntünün piksel karşılaştırması kullanıldı; damage imleci, yanıp sönen imleçleri ve aynı içeriği yeniden çizen programları da değişmiş sayıyor, karşılaştırma yalnızca gerçekten değişen pikselleri buluyor.) Compositor hangi pikselin değiştiğini zaten biliyor (damage). MCP'ye "son bakıştan beri ne değişti" aracı: yalnızca değişen dikdörtgenler ve onların küçük görüntüleri. Ajan her seferinde tüm ekranı okumak zorunda kalmaz; token ve süre maliyeti büyük ölçüde düşer. Başka hiçbir araç bunu yapamıyor, çünkü hiçbiri compositor'ın içinde değil.
2. **Erişilebilirlik ağacının farkı.** (Yapıldı: DENEME 5.23.) `ui_tree` için "son çağrıdan beri eklenen, silinen, değişen öğeler". Aynı amaç: daha az token.
3. **Verilen izinleri görme ve geri alma.** (Yapıldı: DENEME 5.22.) `agentwm msg permissions` ve ekranda bir liste: hangi ajan neye, ne zamana kadar izinli. Süreli izin ("10 dakika"). Windows'un yaklaşımı da bu.
4. **Ajan oturumunu tekrar izleme.** (Yapıldı: DENEME 5.25.) Eylem günlüğü var. Her eyleme küçük bir ekran görüntüsü eklenirse ajanın ne yaptığı sonradan film gibi izlenebilir (yol haritasında Aşama 6'nın kabul ölçütü).
5. **Ajan başına renkli işaretçi.** Ajan kullanıcının bir penceresinde çalışırken kendi işaretçisi o renkte görünsün; çerçeve zaten var.
6. **Pano izni.** Ajan seat'lerinin panoları zaten ayrı. Kullanıcının panosunu okumak ya da ona yazmak ayrı bir izin olabilir. (Yapılmadı, bilerek: ajanın kabuk komutları kullanıcının hesabında ve kullanıcının Wayland soketiyle çalıştığı için ajan `wl-paste` ile panoyu zaten okuyabiliyor; compositor'da bir pano izni gerçek bir koruma olmazdı. Ajan ayrı bir hesapta ya da sandbox'ta çalıştığında anlam kazanır; o zaman yapılmalı.)
7. **Ayar dosyasına include.** (Yapıldı: DENEME 5.24.) niri 26.04'teki gibi `include = ["tema.toml"]`; temaları ayrı dosyada tutmak ve paylaşmak kolaylaşır.
8. **Canlı önizlemeli Alt-Tab ve genel bakış.** (Alt-Tab yapıldı: DENEME 5.28, niri'nin mantığıyla.) Genel bakış yol haritasında Aşama 8'de; Alt-Tab niri'de çok seviliyor.
9. **Ekran paylaşımı göstergesi ve durdurma.** (Yapıldı: DENEME 5.26.) Kim paylaşıyor, `agentwm msg casts` ile görme ve durdurma (niri 26.04).

Kaynaklar: niri 26.04 ve 25.11 duyuruları (alternativeto.net, phoronix.com, linuxiac.com), Microsoft'un "Experimental Agentic Features" ve "Securing AI agents on Windows" sayfaları, computer-use-linux, kwin-mcp, hypruse ve deskwright proje sayfaları.
