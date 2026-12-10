# Deneme listeleri

Her aşamanın sonunda kullanıcının kendi elleriyle yapacağı kontroller. Burada yalnızca bir insanın yapabileceği şeyler var: gözle bakmak, elle kullanmak, karar vermek. Otomatik testleri ajanlar çalıştırıp sonucunu raporluyor.

## Aşama 0

Bu aşamada çalışan bir program yok; testler (62) ajan tarafından çalıştırıldı ve geçti. Senden beklenen yalnızca kararlar:

1. [docs/research/README.md](research/README.md) tablosunu oku. Her satırdaki "plana etkisi" sana mantıklı geliyor mu?
2. [docs/ROADMAP.md](ROADMAP.md) içinde Aşama 1'in parçalarına bak (1.1-1.5). Sıra ya da kapsam değişecekse söyle.

## Aşama 1

Otomatik testler ajan tarafından çalıştırılıyor ve her parçada sonucu yazılıyor. Aşağıdakiler yalnızca elle kullanarak ve gözle bakarak anlaşılacak şeyler.

agentwm'i Plasma'nın içinde bir pencere olarak açmak için (ilk açılış derleme yüzünden birkaç dakika sürebilir):

```bash
scripts/run --config docs/ic-ice.toml
```

İç içe çalışırken Mod tuşu Alt. `docs/ic-ice.toml`, Alt+Shift dil değiştirmeye gittiği için Mod+Shift'li kısayolları Mod+Ctrl'e taşıyor: taşıma Mod+Ctrl+H/J/K/L, pencereyi başka çalışma alanına gönderme Mod+Ctrl+sayı, çıkış Mod+Ctrl+Q.

### 1.1 Compositor'ın taşınması

1. Mod+Enter ile Konsole aç; içinden `kate` ve `dolphin` başlat. Üçü de açılıyor, yazı yazılabiliyor, menüler doğru yerde çıkıyor mu?
2. Layout'ları sırayla dene: Mod+S (scrolling), Mod+T (master), Mod+V (strip), Mod+M (monocle), Mod+W (dwindle). Geçişler ve pencere açılıp kapanma animasyonları göze düzgün geliyor mu?
3. Mod+G ile bir pencereyi kayan yap, Mod+sol tıkla sürükle, Mod+sağ tıkla köşeden boyutlandır. Elde rahat mı?
4. Mod+Z ile son düzen değişikliğini geri al, Mod+Ctrl+Z ile yinele.
5. Pencerede KDE'ye özgü bir eksiklik fark edersen (başlık çubuğu, dosya seçme penceresi, sürükle-bırak) yaz.

### 1.2 Ekran başına dinamik çalışma alanları

Artık çalışma alanı sayısı sabit değil: her ekranın kendi listesi var, listenin sonunda hep bir boş alan duruyor, boş kalan bir alandan ayrılınca o alan kayboluyor. Çok ekranlı davranış (bir ekranda geçiş yapınca diğerinin yerinde kalması, ekran çıkınca alanların öbür ekrana geçip geri dönmesi) otomatik testlerde denendi; iç içe pencerede tek ekran olduğu için elle denenemiyor.

1. Bir pencere açıkken Mod+Page_Down'a birkaç kez bas: bir kez boş alana geçiyor, sonra duruyor mu?
2. O boş alanda bir pencere aç, sonra yine Mod+Page_Down: yeni bir boş alan açılıyor mu?
3. Bu ikinci alandaki pencereyi Mod+Q ile kapat ve Mod+Page_Up ile geri dön; sonra Mod+Page_Down'a bas. Kapanan pencerenin boş alanı kaybolduğu için doğrudan sondaki boş alana gelmen gerekiyor. Bu davranış (niri'deki gibi) sana doğal geliyor mu, yoksa sabit sayıda alan mı isterdin?

### 1.3 `floating` düzeni

Yeni altıncı düzen: çalışma alanındaki bütün pencereler kayan oluyor, istediğin yere taşıyıp boyutlandırabiliyorsun (klasik masaüstü gibi). Kısayolu Mod+O; Mod+N ile düzenler arasında dolaşırken de geliyor.

1. Birkaç pencere açıkken Mod+O'ya bas: pencereler oldukları yerde kalıp kayan hâle geçiyor mu?
2. Mod+sol tıkla sürükleyip taşı, Mod+sağ tıkla köşeden boyutlandır. Sonra Mod+Enter ile iki Konsole daha aç: ilki kendi boyutunda ortada, ikincisi biraz sağ alta kaymış açılıyor mu?
3. Mod+S ile scrolling'e dön, sonra tekrar Mod+O: pencereler senin bıraktığın yerlere dönüyor mu?
4. Kate'te Dosya > Aç penceresi açıkken düzen değiştir: diyalog her düzende kayan kalmalı.
5. Kayan bir pencereyi Mod+sol tıkla ekranın sol ya da sağ kenarına sürükle: imleç kenara değince yarım ekranlık mavimsi bir önizleme çıkıyor, bırakınca pencere oraya oturuyor mu? Köşeler çeyrek ekran, üst kenarın ortası tam ekran veriyor. Önizlemenin rengi ve kenara ne kadar yaklaşınca çıktığı sana uygun mu?

### 1.4 Pencere listesinde pid

Pencere listesi (`agentwm msg windows` ve IPC) artık her pencerenin programının süreç kimliğini (pid) veriyor; Aşama 3'te pencereler AT-SPI ağacıyla bununla eşleşecek. X11 programlarının hepsi xwayland-satellite üzerinden geldiği için onlarda pid boş bırakılıyor. Bu parça ajanlar için; elle denenecek bir şey yok, otomatik testte ve bir X11 programıyla (xmessage) ajan tarafından denendi.

### 1.5 İkinci seat ölçümü

Ölçümü ajan yaptı, elle denenecek bir şey yok. Sonuçlar ve Aşama 2 için önerilen yol: [research/01](research/01-ikinci-seat.md). Kısaca: Qt, GTK, Firefox, foot ve X11 programları ajanın ayrı seat'inden tıklama ve Türkçe yazı alıyor, senin odağın bozulmuyor; Chrome ve Electron ise Wayland'de yalnızca senin seat'ini kullanıyor.

1. Belgenin "Aşama 2 için yol" bölümündeki dört maddeyi oku. Özellikle şu ikisi senin kararın: ajan seat'leri agentwm açılırken hazır açılacak; ajan senin kendi Chrome ve Electron pencerelerine yalnızca izinle ve görünür şekilde, senin seat'in üzerinden girebilecek (bu sırada odağın kısa süre ajana geçecek). Uygun mu?

## Aşama 2

### 2.2 Ajan ekranı, seat'i ve soketi

Config'teki her ajan (varsayılan yalnızca `claude`) için agentwm açılırken ayrı bir ekran (`AGENT-claude`, 1280×800), ayrı bir seat (`agent-claude`) ve ayrı bir Wayland soketi açılıyor. Ajanın başlattığı programlar yalnızca bunları görüyor, senin programların ise bunları hiç görmüyor. Ajanın programları kendi D-Bus oturumunu da alıyor: senin Kate'in açıkken ajan Kate başlatınca ayrı bir Kate açılıyor, seninkine pencere eklenmiyor. Ajan ekranı henüz hiçbir yerde gösterilmiyor; önizleme 2.5'te geliyor. Bu yüzden bu parçada gözle bakılacak bir şey yok. Otomatik testler ve yalıtılmış bir oturumda gerçek Kate ile ajan tarafından denendi.

Yalnızca istersen, iç içe agentwm'deki bir Konsole'dan:

1. `agentwm msg agents` ajanı, ekranını ve seat'ini listeliyor mu?
2. `agentwm msg launch claude kate` sonrası `agentwm msg windows`: Kate `AGENT-claude` ekranında görünüyor ama senin ekranında hiçbir şey açılmıyor mu?

### 2.3 `agentwm mcp` ve ajan araçları

`agentwm mcp --agent claude` artık çalışan bir MCP sunucusu. Claude Code buna bağlanınca ajan kendi ekranında program başlatıp (`launch`), pencereleri listeleyip, ekran görüntüsü alıp, tıklayıp, sürükleyip, kaydırıp, Türkçe karakterler dahil yazı yazıp (`type_text`), kısayollara basıp (`key`, örneğin `ctrl+s`), pencere kapatıp, düzen eylemleri çalıştırıp, pencere açılmasını ve ekranın durulmasını bekleyebiliyor; `notify_user` ile sana kısa bir mesaj gösterebiliyor. Senin pencerelerini ne görüyor ne kapatabiliyor ne de onlara tıklayabiliyor. Yazı senin klavye düzenine göre gidiyor: `İ`, `ğ`, `@` doğru tuşlara çevriliyor.

Bütün araçlar otomatik testte gerçek `agentwm mcp` süreciyle MCP konuşularak denendi. Ajanın ekranını izleyemediğin için (önizleme 2.5'te geliyor) Claude Code ile elle deneme 2.5'ten sonra, aşama sonundaki kabul denemesiyle birlikte yapılacak; şimdilik elle denenecek bir şey yok.

### 2.4 Durdurma tuşu ve işlem kaydı

`Mod+Escape` artık bütün ajanları anında durduruyor: ajanın basılı tuttuğu tuş ve fare düğmeleri bırakılıyor, beklemekte olan işleri hemen hata veriyor ve tekrar basana kadar istediği hiçbir şey yapılmıyor. Ajan kendi klavyesinden `Mod+Escape` gönderirse bu yalnızca kendi penceresine giden sıradan bir tuş oluyor; `agentwm msg action stop-agents` ise yalnızca durdurabiliyor, devam ettiremiyor. Yani ajanları yeniden başlatabilen tek şey senin kendi klavyen. Ajanın her MCP çağrısı (araç, pencere, kısaltılmış girdi, sonuç, zaman) kaydediliyor; kayıt `~/.local/state/agentwm/agents/claude.jsonl` dosyasında duruyor (yalnızca sen okuyabiliyorsun), `agentwm msg agent-log claude` son kayıtları gösteriyor.

Bütün bunlar otomatik testte denendi. Elle bakılacak tek şey bildirim:

1. İç içe agentwm'de `Mod+Escape`'e bas (iç içe çalışırken Mod, Alt tuşu): ekranda "Agents stopped. Press the stop key again to let them go on." yazısı çıkıyor mu? Tekrar basınca "Agents may go on." çıkıyor mu?
2. Bu tuş sana uygun mu, yoksa başka bir tuş mu istersin? (Plasma içinde iç içe çalışırken Plasma bu tuşu kendine alırsa yazı hiç çıkmaz; öyle olursa söyle.)

### 2.5 Ajan ekranının önizlemesi ve kontrolü devralma

`Mod+A` ajanın ekranını senin odaktaki ekranının sağ alt köşesinde küçük (en fazla genişliğin %30'u) ve turuncu çerçeveli gösteriyor; birden çok ajan olunca her basış bir sonrakini gösteriyor, sonuncudan sonra önizleme kapanıyor. `Mod+Shift+A` ajanın ekranını devralıyor: ekran ortada büyük gösteriliyor (ajanın ekranından büyük değil, yazılar keskin kalsın diye), geri kalanı kararıyor, klavyen ve faren ajanın penceresinde çalışıyor; ajan bu sırada bekliyor ama ekranına bakabiliyor (örneğin sen şifre girerken). Tekrar basınca ekran ajana geri dönüyor; bunu yalnızca senin klavyen yapabiliyor. Kısayolların (`Mod+Escape` gibi) devralma sırasında da çalışıyor.

Otomatik testte resimler piksel piksel ve girdinin nereye gittiği denendi. Elle bakılacaklar (iç içe çalışırken Mod, Alt tuşu):

1. İç içe agentwm'de bir Konsole'dan `agentwm msg launch claude kate` çalıştır, sonra `Mod+A`'ya bas. Sağ altta turuncu çerçeve içinde ajanın Kate'i görünüyor mu? Önizlemenin boyutu ve yeri sana uygun mu?
2. `Mod+Shift+A`'ya bas, Kate'e tıklayıp biraz yazı yaz (Türkçe karakterler dahil). Yazı ve tıklamalar Kate'e gidiyor mu, imleç doğru yerde mi? Kararan arka plan ve üstteki bildirim yazısı rahatsız ediyor mu?
3. Tekrar `Mod+Shift+A`'ya bas: kendi pencerene yazabiliyor musun? Sonra `Mod+A` ile önizlemeyi kapat.
