# Deneme listeleri

Her aşamanın sonunda kullanıcının kendi elleriyle yapacağı kontroller. Burada yalnızca bir insanın yapabileceği şeyler var: gözle bakmak, elle kullanmak, karar vermek. Otomatik testleri ajanlar çalıştırıp sonucunu raporluyor.

## Aşama 0

Bu aşamada çalışan bir program yok; testler (62) ajan tarafından çalıştırıldı ve geçti. Senden beklenen yalnızca kararlar:

1. [docs/research/README.md](../research/README.md) tablosunu oku. Her satırdaki "plana etkisi" sana mantıklı geliyor mu?
2. [docs/ROADMAP.md](ROADMAP-2026-12.md) içinde Aşama 1'in parçalarına bak (1.1-1.5). Sıra ya da kapsam değişecekse söyle.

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

Ölçümü ajan yaptı, elle denenecek bir şey yok. Sonuçlar ve Aşama 2 için önerilen yol: [research/01](../research/01-ikinci-seat.md). Kısaca: Qt, GTK, Firefox, foot ve X11 programları ajanın ayrı seat'inden tıklama ve Türkçe yazı alıyor, senin odağın bozulmuyor; Chrome ve Electron ise Wayland'de yalnızca senin seat'ini kullanıyor.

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

### 2.6 İlk ajan görev testleri

`scripts/agent-tasks` gerçek bir Claude Code'u (Opus 5.5) MCP üzerinden, geçici klasörlerle açılmış ayrı bir agentwm'e bağlayıp üç görev veriyor: Kate'te Türkçe karakterli bir metni yazıp dosyaya kaydetmek, Dolphin'de klasör oluşturmak, Konsole'da bir komut çalıştırıp çıktısını okumak. Bu sırada senin yerine bir pencereye yarım saniyede bir tuş basılıyor. Sonuç dosyadan kontrol ediliyor. Ajan yalnızca o görevin programını açmış olmalı (komutla dosya oluşturup kestirmeden gidemesin diye). Senin pencerenin de odağını ve hiçbir tuşunu kaybetmemiş olması gerekiyor. Her koşu `tests/agent-tasks/results.jsonl` dosyasına ekleniyor; ajan API'si değiştikçe bu dosyayla karşılaştırılacak.

- **Sonuç (16b4cba, 11 koşu):** hepsi başarılı, senin pencereni hiçbirinde etkilemedi. Adım sayısı Kate'te 14, Dolphin'de çoğunlukla 17-19 (bir kez 33), Konsole'da 5-8. Bir görev 10-40 saniye ve 0,05-0,18 dolar tuttu.
- **Testlerin bulduğu hata:** Dolphin 1280×800'de iki kat adım atıyordu. Nedeni ekran boyutu değildi: menüden açılan pencere ("Yeni Klasör") ajanın yazısını almıyordu, ajan pencereyi kendisi odaklamak zorunda kalıyordu. Smithay, kapanan menünün klavyeyi tutmasını bir sonraki tuşa kadar sürdürüyor ve o tuşu menünün penceresine veriyor. Bu düzeltildi ve kendi otomatik testi yazıldı. Senin klavyende bu sorun yoktu, ayrıca denendi.
- **Ekran boyutu:** iki boyutta da sonuç aynı çıktı. 1280×800 varsayılan kalıyor: ekran görüntüsü küçültülmüyor, ajan koordinatları çevirmek zorunda kalmıyor. Ajan ekranındaki programlar artık monocle düzeninde açılıyor, her biri ekranı dolduruyor (config'te `[agents] layout`).
- **Boştaki ajan ekranının maliyeti:** ajan ekranı hiç çizilmiyor. Boş bir ajan ekranı agentwm'e saniyede yaklaşık 2 ms işlemci süresi ekliyor (bir çekirdeğin binde ikisi) ve hiç bellek eklemiyor; ajanın DBus oturumu ancak ilk programıyla açılıyor. Ajan ekranında boşta duran bir Kate saniyede yaklaşık 4 ms daha ve 100 MiB bellek (Kate'in kendisi) tutuyor.

Bu parça otomatik; elle bakılacak bir şey yok.

### Aşama 2'nin kabulü

Bunun için Claude Code'a agentwm aracının eklenmesi gerekiyor (`claude mcp add -s user agentwm -- ~/Projects/agentwm/target/run/agentwm mcp --agent claude`; senin Claude Code ayarını değiştirdiği için onayınla ben ekliyorum). Elle bakılacaklar (iç içe çalışırken Mod, Alt tuşu):

1. `scripts/run --config docs/ic-ice.toml` ile iç içe agentwm'i aç, içinde `Mod+Return` ile bir Konsole aç ve yazmaya başla.
2. Plasma'da bir terminalde `claude`'u aç ve şunu iste: "agentwm'de kendi ekranında Kate'i aç, 'Merhaba agentwm' yaz ve ~/agentwm-deneme.txt olarak kaydet; sonra Dolphin'de ev klasöründe agentwm-klasör adlı bir klasör oluştur. Yalnızca agentwm araçlarını kullan."
3. Ajan çalışırken kendi Konsole'una yazmaya devam et: yazın kesiliyor ya da odak kayıyor mu?
4. `Mod+A` ile ajanı sağ alttan izle. `Mod+Shift+A` ile ekranını devral, biraz kullan, tekrar basıp geri ver.
5. Ajan çalışırken `Mod+Escape`'e bas: ajan hemen durmalı ve Claude Code durdurulduğunu söylemeli. Tekrar basınca devam edebilmeli.
6. Sonunda dosya ve klasör oluşmuş mu? Önizlemenin yeri ve boyutu, ajan ekranında programların ekranı doldurması ve bildirim yazıları sana uygun mu?

Kabul denemesinde çıkan iki hata düzeltildi (kendi testlerimle doğruladım, senden ek bir adım gerekmiyor):

- Ajanın ekran görüntüleri baş aşağı geliyordu. Smithay'in GL çizicisi ekran dışı tampona zaten üst satır başta olacak şekilde çiziyor; bizim kod satırları bir kez daha çeviriyordu. İç içe pencerede senin ekranının görüntüsü düz çıkıyordu, çünkü orada iki çevirme birbirini götürüyordu; gerçek ekranda (TTY) seninki de ters çıkardı. Plasma içinde ayrı bir agentwm'le iki ekranın görüntüsünü eski ve yeni kodla aldım: eskisinde ajan ekranı ters, yenisinde ikisi de düz.
- `launch`'un verdiği pid pencerenin pid'i değildi. Kate bir terminale bağlıyken kendini yeni bir süreçte yeniden başlatıp kapanıyor; agentwm'i terminalden açınca başlattığı programlar o terminali görüyordu. Artık agentwm programları terminalden ayrı, kendi oturumlarında başlatıyor; terminale bağlı açılan agentwm'de Kate'in pencere pid'i `launch`'un verdiğiyle aynı çıktı. Bunu bir birim testi de koruyor.

Bu düzeltmeler `scripts/run`'ı yeniden çalıştırınca devreye girer; denemeyi tekrar yaparsan ajan artık tıklayarak da ilerleyebilir.

## Aşama 3

### 3.1 AT-SPI köprüsü

Ajan artık pencerelerin erişilebilirlik ağacını okuyabiliyor. Ağaçta düğmeler, menüler ve metin alanları adlarıyla ve pencere içindeki konumlarıyla yer alıyor. Ajan bu öğelere koordinat tahmin etmeden basabiliyor. Dört yeni MCP aracı var:
- `ui_tree`: pencerenin görünen öğelerini satır satır verir.
- `find_element`: öğeyi ada, role ya da metne göre bulur.
- `element_action`: öğenin eylemini çalıştırır. Öğenin kendi eylemi yoksa ya da program odak vermeyi desteklemiyorsa (GTK), öğenin ortasına tıklar.
- `wait_for_element`: bir öğe görünene ya da kaybolana kadar bekler.

Ajanın başlattığı programlarda erişilebilirlik kendiliğinden açılıyor:
- agentwm, ajanın D-Bus oturumuna AT-SPI veri yolunu kendisi kuruyor (`at-spi-bus-launcher`, dbus-daemon ile).
- Qt'ye gereken ortam değişkenleri veriliyor; Chromium ve Electron programlarına `--force-renderer-accessibility` bayrağı ekleniyor.
- "Erişilebilirlik açık" anahtarı bellekte tutuluyor, senin masaüstü ayarlarına (dconf) yazılmıyor.

Kendi denemelerimde:
- **KWrite (Qt):** ağaç 40 ms'de geldi. Düğme konumuna tıklamak doğru düğmeye bastı. "File" menüsünün öğeleri konumlarıyla göründü. Kayıt penceresinin ağacı da okundu.
- **GTK 4:** menü öğeleri adlarıyla göründü. Pencerenin "About" eylemi imleç kullanılmadan çalıştı.
- **Chrome:** web sayfasındaki bir düğmeye imleç kullanılmadan basıldı.

Bunları bir entegrasyon testi de koruyor (GTK 4 örnek uygulamasıyla).

Bilinen sınırlar:
- GTK açılır menülerindeki konumlar birkaç piksel kayık olabiliyor. Menü öğeleri için `element_action` kullanılmalı.
- Simge düğmelerinin çoğunun adı yok; onlar için ekran görüntüsü gerekiyor.

Elle bakılacak bir şey yok: aynı denemeyi ajan görev testleri (3.2) gerçek bir ajanla yapıyor.

### 3.2 Görev testleri genişledi

`scripts/agent-tasks`'a iki görev eklendi:
- `kate-sort`: Kate'te bir dosyanın satırları Kate'in kendi sıralama komutuyla (menüden) sıralanıyor ve dosya kaydediliyor.
- `chrome-form`: Chrome'da bir formda ad yazılıyor, onay kutusu işaretleniyor, listeden şehir seçiliyor ve Gönder'e basılıyor.

Beş görev (kate-save, dolphin-folder, konsole-read, kate-sort, chrome-form) iki tur, yeni iki görev bir tur daha koşturuldu: **12 koşunun 12'si başarılı**. Senin pencerene giden tuşların hiçbiri kaybolmadı. Koşu başına maliyet 0,05–0,40 dolar.

Ajan Kate ve Dolphin'de ağacı kendiliğinden kullandı. Chrome'da ekran görüntüleri yetti. Bir kate-sort koşusu 61 adım sürdü: menüde sıralama komutunu bulmak zaman aldı. Ayrıntılar `tests/agent-tasks/results.jsonl` dosyasında.

Elle bir şey yapman gerekmiyor; bu testleri ben koşturuyorum.

### 3.3 GTK görevi ve Aşama 3'ün sonu

`gtk-save` görevi eklendi: ajan GTK 4 metin düzenleyicisinde (gtk4-print-editor) yazı yazıp dosyayı kaydediyor. İlk koşu düştü. Sebep ajan değil test ortamıydı: GTK'nın ayar şemaları geçici ortamda bulunamıyordu ve program kaydetme penceresini açarken kapanıyordu. Ortam düzeltildikten sonra 3 koşunun 3'ü başarılı. Kate menü görevi de bir kez daha geçti.

Aşama 3 için toplam: Qt (Kate, Dolphin, Konsole), GTK 4 ve Chrome'da, ortam hatası dışındaki 16 koşunun 16'sı başarılı. Ajan menülerde ve formlarda düğmelere ağaç üzerinden, koordinat tahmin etmeden basıyor. Firefox sistemde olmadığı için denenmedi.

Elle bakılacak bir şey yok. Bir sonraki aşamaya geç dediğinde Aşama 3'ü onaylanmış sayıp `stage-3` etiketini atacağım.

## Aşama 4

### 4.1 Kontrol soketi ajanlara kapandı

`agentwm msg`'in kullandığı kontrol soketi artık isteği kimin gönderdiğine bakıyor. Bir istek ajana ait sayılıyorsa o ajan yalnızca kendisiyle ilgili şeyleri yapabiliyor; pencere ve çalışma alanı listelerinde de yalnızca kendi ekranını görüyor. Bir istek şu durumlarda ajana ait sayılıyor:
- ajanın başlattığı bir programdan ya da onun alt süreçlerinden geliyorsa,
- ajanın D-Bus servislerinden geliyorsa,
- `agentwm mcp`'yi çalıştıran istemciden (örneğin Claude Code'un Bash komutlarından) geliyorsa.

Böyle bir istek senin çalışma alanını değiştiremiyor, pencereni kapatamıyor, senin klavyenden tuş basamıyor, senin ekranının görüntüsünü alamıyor ve başka bir ajan adına iş yapamıyor. Tek izin verilen şey bütün ajanları durdurmak.

Bir test bunu iki yoldan deniyor: ajanın açtığı bir kabuk (işaret değişkeni silinmiş olsa bile) ve MCP istemcisinin kendi kabuğu. Senin tarafındaki istekler eskisi gibi çalışıyor. Ajan görev testi de bu değişiklikle geçti.

Elle bakılacak bir şey yok.

### 4.2 İzin sorusu ve senin masaüstün için MCP araçları

Ajan artık senin masaüstünü de yönetebiliyor, ama yalnızca sen izin verince. Beş yeni MCP aracı var:
- `user_desktop`: ekranların, çalışma alanların ve pencerelerin.
- `user_screenshot`: ekranlarından birinin görüntüsü.
- `user_action`: config dilinde bir pencere yöneticisi eylemi (`focus-workspace 2`, `set-layout master`, `move-to-workspace 3` gibi).
- `user_window`: bir pencereni odaklamak ya da kapatmak.
- `user_launch`: senin ekranında program başlatmak.

Ajan bunlardan birini ilk kez kullanınca ekranın üstünde mavi bir soru çıkıyor. Soruda hangi ajanın ne istediği ve ajanın kendi açıklaması yazıyor:
- **1** bir kez: yalnızca bu istek.
- **2** bu oturum: agentwm kapanana kadar.
- **3** her zaman: `~/.config/agentwm/permissions.toml` dosyasına yazılır. Dosyadan satırı silince geri alınır, agentwm'i yeniden başlatmak gerekmez.
- **Esc** hayır.

İzin iki türlü:
- **Görme:** liste ve ekran görüntüsü.
- **Dokunma:** düzenleme, odaklama, kapatma, başlatma. Dokunma izni görmeyi de kapsıyor.

Güvenlik için:
- Soru ekrandayken klavyen yalnızca soruya gidiyor. Soru çıktıktan sonraki ilk 0,6 saniyede basılan tuşlar cevap sayılmıyor, böylece yazarken yanlışlıkla cevap vermezsin.
- Ajanların girdisi soru açıkken duruyor. Ajanın kendi tuşları soruya hiçbir yoldan ulaşamıyor.
- Ajan durdurulunca bekleyen soruları siliniyor.
- Ajan programın dışındaki tehlikeli eylemleri (spawn, quit, ajan tuşları) hiç isteyemiyor.

Bunların hepsini iki entegrasyon testi deniyor: biri soket üzerinden dört cevabın her birini, öbürü MCP aracının cevabı beklemesini.

Elle bakılacak tek şey (iç içe ya da gerçek oturumda): bir ajana senin masaüstünde bir şey yaptır (örneğin "agentwm'de çalışma alanlarımı master düzenine al") ve sorunun okunaklı olup olmadığına, cevabın tuşla çalışıp çalışmadığına bak. Bunu ayrı bir deneme olarak yapmana gerek yok, günlük kullanımda karşına çıktığında bakman yeter.

### 4.3 Senin pencerelerinde girdi, renkli çerçeve ve hand_over

Üç yeni araç ve bir değişiklik var:
- **`user_input`:** ajan senin bir pencerene tıklayabiliyor, çift tıklayabiliyor, yazı yazabiliyor, tuş basabiliyor ve kaydırabiliyor.
  - İzin uygulama başına soruluyor. Kate'e izin vermek Firefox'a vermek demek değil.
  - Girdi senin imlecin ve klavyenle gidiyor; pencere önce odaklanıp öne getiriliyor.
  - Ajanın bastığı tuşlar senin kısayollarını hiçbir zaman çalıştırmıyor. Testte ajan `Alt+X`'e bastı, bağlı kısayol çalışmadı; aynı tuşlara sen basınca çalıştı.
- **`user_screenshot`** artık tek bir pencerenin görüntüsünü de alabiliyor. Bunun için o uygulamayı görme izni yetiyor, bütün masaüstünü görme izni gerekmiyor.
- **Renkli çerçeve:** ajan bir penceren içinde çalışırken pencerenin etrafında turuncu bir çerçeve ve sol üstte ajanın adı çıkıyor. Son girdiden 4 saniye sonra kayboluyor.
- **`hand_over`:** ajan bir adımı sana bırakabiliyor (şifre girmek, ödemeyi onaylamak, captcha gibi).
  - Ekranın üstünde mavi bir not çıkıyor.
  - O sırada tuşların normal şekilde pencereye gidiyor ve ajanlar senin pencerelerine girdi gönderemiyor.
  - İşin bitince **Super+Enter**, yapmayacaksan **Super+Backspace**.

Bir soru ekrandayken ajanlar senin hiçbir pencerene girdi gönderemiyor. Bunları bir entegrasyon testi deniyor. Testi bilerek bozduğum denemede (çerçeveyi kaldırınca) test hatayı yakaladı.

Henüz yok: senin pencerelerinin erişilebilirlik ağacı (`ui_tree`). Bunun için senin oturumunda erişilebilirliği açmak gerekiyor; bu senin masaüstü ayarlarına dokunduğu için ayrıca soracağım.

Elle bakılacak bir şey yok. Günlük kullanımda ajan bir pencerende çalışırken çerçeve ve etiket göze batıyor ya da yetersiz kalıyorsa söylemen yeter.

Görev testlerine `user-layout` eklendi: ajandan senin masaüstündeki çalışma alanını master düzenine alması isteniyor. İzin önceden dosyaya yazılı, çünkü testte soruyu cevaplayacak kimse yok. Gerçek ajan işi iki adımda yaptı (`user_desktop`, sonra `user_action`). Senin pencerene giden tuşların hiçbiri kaybolmadı.

### 4.4 Senin pencerelerinin erişilebilirlik ağacı

Ajan artık senin pencerelerinin düğmelerini, menülerini ve yazı alanlarını yapısal olarak okuyabiliyor (`user_ui_tree`, `user_find_element`). Bu öğelere `element_action` ile basabiliyor.
- **İzinler:** okumak için o uygulamayı görme izni, basmak için dokunma izni soruluyor; ikisi ayrı.
- **Çerçeve:** basarken pencerede yine turuncu çerçeve çıkıyor.
- **Veri yolu:** agentwm açılırken senin oturumunda bir erişilebilirlik veri yolu yoksa kendisi başlatıyor.
  - Ayar yalnızca bellekte tutuluyor; dconf'a ya da masaüstü ayarlarına hiçbir şey yazılmıyor.
  - agentwm kapanınca veri yolu da kapanıyor.
  - Masaüstünün zaten bir veri yolu çalıştırıyorsa ona dokunulmuyor.
- **NixOS ortam değişkenleri:** NixOS her programda erişilebilirliği ortam değişkenleriyle kapatıyor (`NO_AT_BRIDGE=1`, `GTK_A11Y=none`; `/etc/set-environment`). agentwm'in başlattığı programlarda (kısayollar, başlangıç programları, `spawn`) bu değişkenler kaldırılıyor ve Qt'ye ağacını her zaman kurması söyleniyor. Programlar bu yüzden biraz daha fazla iş yapabilir.
- **Kapatmak istersen:** config'e `[agents]` altında `user_accessibility = false` yaz.
- **Ağacı olmayan programlar:** agentwm'den önce açılmış ya da başka yoldan başlatılmış programların ağacı olmayabilir. Ajan o zaman ekran görüntüsüyle çalışıyor.

Bunları bir entegrasyon testi deniyor. Test senin oturumun yerine kendi geçici D-Bus oturumunu kullanıyor; gerçek oturumuna dokunulmadı. Test bir GTK 4 programının ağacını okuyor, yazı alanını buluyor ve ona basıyor. Ayrıca şunları gösteriyor: izin yokken soru çıkıyor, görme izni dokunma izni sayılmıyor, çerçeve çiziliyor. Dokunma izni kontrolünü bilerek bozduğum denemede test hatayı yakaladı.

Elle bakılacak bir şey yok. Günlük kullanımda bir programın yavaşladığını ya da tuhaf davrandığını görürsen söyle; ilk şüpheli bu ayar olur.

## Aşama 5

### 5.1 Oyunlar ve uygulamalar için protokoller

- **İşaretçi kilidi ve göreli hareket** (`pointer-constraints`, `relative-pointer`): oyunlar ve 3B programlar fareyi pencerede tutup fareyle bakışı göreli hareketten okuyabiliyor.
  - Kilit yalnızca klavyenin olduğu pencerede ve işaretçi onun üstündeyken tutuyor.
  - Başka bir pencere klavyeyi alınca kilit kalkıyor; işaretçi bir oyunda takılı kalmıyor.
- **Pano yöneticileri** (`ext-data-control`, `wlr-data-control`): cliphist ve `wl-paste --watch` gibi araçlar senin panonu izleyebiliyor. Ajanların programları bu protokolleri görmüyor, yani senin panonu okuyamıyorlar.
- **Küçük protokoller:** `xdg-foreign` (portal dosya pencerelerinin doğru pencereye bağlanması) ve `single-pixel-buffer`.

Bunları testler deniyor: işaretçi kilitlenince yerinde kalıyor ama program göreli hareketi alıyor, başka pencere açılınca kilit kalkıyor, ajan programları pano protokollerini görmüyor. Kilidi bilerek bozduğum denemede test hatayı yakaladı. Gerçek oyunlarla deneme, oturum hazır olunca (5.5) günlük kullanımda olacak.

### 5.2 Kilit ekranı ve boşta kalma

- **Kilit ekranı** (`ext-session-lock`, hyprlock için):
  - Kilitliyken her ekranda yalnızca kilit ekranı görünüyor; kilit programı henüz çizmediyse ekran siyah.
  - Tuşlar ve fare yalnızca kilit ekranına gidiyor, hiçbir kısayol çalışmıyor (sanal terminale geçiş tuşları hariç).
  - Ajanlar kilitliyken senin masaüstüne hiçbir şekilde ulaşamıyor: soru da sorulmuyor, görüntü alınamıyor, girdi gönderilemiyor. Kendi ekranlarında çalışmaya devam ediyorlar.
  - Önizleme ve devralma kilitlenince kapanıyor.
  - Kilit programı çökerse oturum kilitli kalıyor.
  - Ajanların programları ekranını kilitleyemiyor.
- **Boşta kalma** (`ext-idle-notify`, hypridle için): yalnızca senin gerçek girdin sayılıyor; ajanların yaptıkları ekranı uyanık tutmuyor.
- **Ekranı uyanık tutma** (`idle-inhibit`): video oynatıcılar ekranın kararmasını engelleyebiliyor. Ajanların programları bunu yapamıyor.

Bunları bir entegrasyon testi deniyor. Test kilit ekranı açan bir program kullanıyor ve şunları gösteriyor: ekranda yalnızca kilit görünüyor, tuşlar yalnızca ona gidiyor, kısayol çalışmıyor, ajan reddediliyor ve soru çıkmıyor, Enter ile kilit açılınca masaüstü geri geliyor. Kilitliyken tuş yönlendirmesini ve ajan reddini ayrı ayrı bilerek bozduğum denemelerde test ikisini de yakaladı. hyprlock ve hypridle ile gerçek deneme oturum hazır olunca (5.5) olacak.

### 5.3 Ekran görüntüsü ve ekran paylaşımı

- **Pencere listesi** (`ext-foreign-toplevel-list`): senin pencerelerin, ekran paylaşımı ve görüntü araçlarına listeleniyor. Her pencerenin kimliği `agentwm-<pencere numarası>`.
- **Ekran ve pencere kopyalama** (`ext-image-copy-capture`): grim ile ekran görüntüsü alınabiliyor (`grim`, tek ekran için `grim -o EKRAN`, tek pencere için `grim -T agentwm-<numara>`). xdg-desktop-portal-wlr de aynı yolla tarayıcıda ve Discord'da ekran ya da pencere paylaşımı yapıyor.
- **Görüntüde ne var:** ekranda ne görüyorsan o: ajan çerçeveleri ve soru bandı dahil. Kilitliyken kilit ekranı.
- **Ajanlar:** ajanların programları bu protokolleri görmüyor; senin ekranını kopyalayamıyor, pencerelerini listeleyemiyorlar.
- **Şimdilik sınırlar:** paylaşım ortak bellek üzerinden, saniyede en fazla yaklaşık 60 kare. Yüksek çözünürlükte işlemciye biraz yük olabilir. GPU üzerinden doğrudan paylaşım (dmabuf) gerekirse sonra eklenecek.

Bunları bir test grim'le deniyor: bütün ekranın görüntüsü doğru, tek pencerenin görüntüsü tam o pencerenin boyutunda ve yalnızca onu içeriyor, ajanın çalıştırdığı grim başarısız oluyor. Tarayıcı ve Discord'da paylaşım oturum hazır olunca (5.5) denenecek.

### 5.4 Giriş ekranında "agentwm" oturumu

agentwm artık giriş ekranından seçilebilen bir oturum olarak kurulabiliyor:
- **Paket:**
  - `agentwm-session` betiği, `agentwm.service` systemd kullanıcı birimi ve giriş ekranı için `agentwm.desktop` geliyor.
  - Portal ayarı da geliyor: ekran paylaşımı ve ekran görüntüsü xdg-desktop-portal-wlr'den, dosya seçici ve geri kalanı -gtk'den.
- **Oturum açılınca agentwm:**
  - Ekranın yerini D-Bus'a ve systemd'ye bildiriyor; böylece portallar ve sonradan başlayan programlar ekranı buluyor.
  - systemd'ye hazır olduğunu söylüyor ve `session_startup` listesini çalıştırıyor: Waybar, swaync ve boşta kilit için hypridle.
- **Hazır ayarlar:** Waybar, hypridle ve hyprlock için kendi ayar dosyan yoksa agentwm'in hazır ayarları kullanılıyor (`agentwm-defaults`). Kendi dosyanı `~/.config/waybar/` ya da `~/.config/hypr/` altına koyarsan o kullanılıyor.
  - hypridle 10 dakika girdi olmayınca kilitliyor.
  - Waybar'da çalışma alanları, görev çubuğu, saat, tepsi, ses, ağ, pil ve bildirim düğmesi var. Çalışma alanları ve görev çubuğu sonraki parçada eklenecek protokollerle dolacak.
- **Yeni kısayollar:**
  - **Mod+Space** başlatıcı (fuzzel).
  - **Mod+Alt+L** ekranı kilitler.
  - **Print** bütün ekranın görüntüsünü alır; **Shift+Print** bir bölgenin görüntüsünü alır. Görüntü `~/Pictures/Screenshots`'a kaydediliyor ve panoya kopyalanıyor.
- **NixOS modülü (`programs.agentwm.enable = true`):**
  - Oturumu giriş ekranına ekliyor, portalları kuruyor.
  - hyprlock'un şifre kontrolü için PAM ayarını yapıyor.
  - Plasma'nın yerine geçen programları kuruyor: waybar, swaync, fuzzel, hyprlock, hypridle, grim, slurp, wl-clipboard.
  - Plasma oturumu yerinde kalıyor.
  - Sonradan düzeltme: portal ayarı Plasma'nınkini ezmeyecek şekilde eklendi (önce Plasma'nın portal ayarını düşürüyordu). Oturum, şifre isteyen işlemler için hyprpolkitagent'i başlatıyor; Plasma'da o çalışmıyor, Plasma kendi aracını kullanıyor.
  - swaync, bildirim servisi olarak Plasma'nınkiyle yarışmasın diye D-Bus etkinleştirme dosyası olmadan kuruluyor; agentwm oturumu onu kendisi başlatıyor.

Neyle denendi:
- Bir test, `--session` ile açılan agentwm'in systemd'ye "hazırım" dediğini ve oturum programlarını başlattığını gösteriyor. `--session` olmadan bunların hiçbiri olmuyor.
- Modül bir NixOS sistemine eklenip sistem değerlendirildi: oturum listesinde "agentwm" çıkıyor, portallar ve hyprlock PAM ayarı yerinde.
- Paket derlendi; betikler ve birimler doğru yerlere kuruluyor.

Henüz senin sistemine eklenmedi; Config reposuna eklemek ayrı bir adım.

### 5.5 Panelde çalışma alanları ve görev çubuğu

Waybar gibi paneller artık agentwm'in çalışma alanlarını ve pencerelerini görebiliyor:
- **Çalışma alanları:** Her ekranın çalışma alanları panelde numarasıyla görünüyor; gösterilen işaretli. Birine tıklayınca o çalışma alanı açılıyor.
- **Görev çubuğu:** Senin pencerelerin simgeleriyle görünüyor; odaktaki işaretli. Tıklayınca o pencere öne geliyor, orta tıkla kapanıyor.
- Ajanların ekranları ve pencereleri panelde görünmüyor. Ajanların programları bu bilgilere hiç ulaşamıyor.
- Hazır Waybar görünümü simgeleri için gereken yazı tipi NixOS modülüne eklendi.

Neyle denendi:
- Bir test, panel gibi davranan bir programla şunları gösteriyor: çalışma alanı listesi ve değişimleri, tıklayınca çalışma alanı açılması, pencerenin öne gelmesi ve kapanması, ajan penceresinin listede olmaması.
- Başka bir test, ajan programlarının bu protokolleri hiç görmediğini gösteriyor.
- Gerçek Waybar, agentwm'in hazır ayarlarıyla ekransız bir agentwm'de çalıştırılıp ekran görüntüsü alındı: üç çalışma alanı ve üç pencere doğru görünüyor.

Elle denemen gereken bir şey yok; gerçek oturumda günlük kullanımda göreceksin.

### 5.6 Ekran ayarı programları

kanshi, wdisplays ve wlr-randr gibi programlar artık ekranları ayarlayabiliyor:
- Ekranların yeri, ölçeği, döndürülmesi ve çözünürlüğü değiştirilebiliyor; gerçek oturumda bir ekran kapatılıp açılabiliyor.
- Programın yaptığı ayar, config dosyasındaki `[outputs]` ayarının üstüne geçiyor. Config dosyasını değiştirip kaydedince config'deki ayarlar geri geliyor.
- Ekranın yapamadığı bir çözünürlük ya da bütün ekranları kapatan bir ayar reddediliyor, hiçbir şey değişmiyor.
- Ajanların ekranları listede görünmüyor. Ajanların programları ekran ayarına hiç ulaşamıyor.

Neyle denendi:
- Bir test wlr-randr ile şunları gösteriyor: iki ekranın yeri değişiyor ve biri 2 kat ölçekleniyor; program değişikliği görüyor; olmayan bir çözünürlük reddediliyor; config kaydedilince eski ayar geri geliyor.
- Ajan programlarının bu protokolü görmediği de test ediliyor.

Gerçek ekranda çözünürlük değiştirme ve ekran kapatma ekransız denenemiyor; ilk oturumda istersen `wdisplays` ile bir kez bak.

### 5.7 Gece ışığı

wlsunset ve gammastep gibi gece ışığı programları artık ekranın renklerini ayarlayabiliyor:
- Program ekranın renk tablolarını değiştiriyor; program kapanınca renkler normale dönüyor.
- Aynı ekranı aynı anda yalnızca bir program ayarlayabiliyor.
- Ajanların programları buna hiç ulaşamıyor.
- NixOS modülü wlsunset'i kuruyor ama kendiliğinden başlatmıyor; istersen `session_startup` listesine eklenebilir.

Neyle denendi:
- Renk tablosu olmayan bir ekranda (testlerdeki ekransız ekran) programa "olmuyor" cevabı gidiyor; program takılı kalmıyor.
- Ajan programlarının bu protokolü görmediği test ediliyor.

Elle denemen gereken tek şey: gerçek oturumda bir terminalde `wlsunset -T 4001 -t 4000` çalıştır, ekran sararmalı; Ctrl+C ile kapatınca renkler normale dönmeli.

### 5.8 Gerçek oturumda ilk giriş

agentwm, Config reposuna eklendi (`modules/nixos/desktop/agentwm.nix`) ve sistem derlendi. Sistem etkinleştirilince giriş ekranında Plasma'nın yanında "agentwm" çıkacak; Plasma olduğu gibi kalıyor.

Derlenen sistemde kontrol edildi: "agentwm" oturumu var, Plasma'nın ve agentwm'in portal ayarları ikisi de yerinde, bildirim servisi olarak yalnızca Plasma'nınki kayıtlı.

Elle denemen gerekenler (testlerin gösteremediği, gerçek donanım isteyen şeyler):
1. Plasma'dan çıkış yap, giriş ekranında "agentwm"i seç ve gir. Üstte Waybar görünmeli.
2. Mod+Space ile fuzzel'i aç, bir program başlat.
3. Bir tarayıcıda ya da Discord'da ekran paylaşımını dene; ekran seçme penceresi çıkmalı.
4. Mod+Alt+L ile kilitle, şifrenle aç.
5. Steam'den bir oyun aç.
6. İstersen gece ışığı için bir terminalde `wlsunset -T 4001 -t 4000`; ekran sararmalı.
Bir şey bozulursa çıkış yapıp Plasma'yla gir. HDMI monitör şimdilik bu oturumda çalışmaz (HDMI çıkışı NVIDIA'ya bağlı).

### 5.9 İlk girişte çıkan hatalar

İlk iki agentwm girişinin günlükleri incelendi:
- **Polkit şifre penceresi (hyprpolkitagent) her açılışta çöküyordu.** Hyprland'in araç kiti `wl_compositor`'ın 6. sürümünü istiyor, agentwm 5. sürümü veriyordu; program bağlantıyı kaybedip çöküyordu. agentwm artık 6. sürümü veriyor. İç içe bir agentwm'de program artık düzgün açılıyor.
- **Kilit ekranı (hyprlock) her kilitlemede çökecekti.** hyprlock eski ekran kopyalama protokolünü (`wlr-screencopy`) var sayıyor, yoksa çöküyor. agentwm artık bu protokolü de veriyor (yeni `ext-image-copy-capture`'ın yanında). İç içe agentwm'de hyprlock artık oturumu kilitleyip şifre alanını çiziyor. Bu protokol de yalnızca senin programlarına açık; ajanlar göremiyor.
- **Donma sanılan şey:** iki oturumda da açıldıktan yaklaşık 6 saniye sonra oturumun içinden bir `reboot` komutu geldi; günlükteki "Permission denied" hataları kapanış sırasında oluştu. agentwm'in kendisinde bir çökme görünmüyor.
- **Ajan programları artık cüzdan ve portal başlatamıyor:** ajanların D-Bus oturumu sistemin servislerini kullanıyor ama gizli anahtar deposu (KWallet, GNOME Keyring, KeePassXC) ve portal servisleri bu listeden çıkarıldı. Claude uygulamasının oturumunun kapanmasının muhtemel nedeni buydu.

Testler: istemcilerin `wl_compositor` 6 aldığı, eski protokolle ekranın doğru renk ve boyutla kopyalandığı, ajanların bu protokolü görmediği ve ajan programlarının cüzdan servisini başlatamadığı birer testle gösteriliyor; her biri bilerek bozulunca test başarısız oldu.

Elle denemen gereken: agentwm'e girince Mod+Alt+L ile kilitle ve şifrenle aç; sonra 5.8'in geri kalanı.

### 5.10 KDE'den GNOME + agentwm'e geçiş

Config'te Plasma ve SDDM kaldırıldı; giriş ekranı GDM, yedek oturum GNOME. Yeni sistem bir sonraki açılışta etkin olacak.
- KDE kısayolları agentwm ayarına taşındı (`Config/modules/home/desktop/agentwm/config.toml`). KDE'dekiler kazandı; çakışan agentwm tuşları Meta+Alt'a geçti (düzenler Meta+Alt+S/T/W/N, geri al Meta+Alt+Z, yinele Meta+Ctrl+Z).
- KWallet'teki 14 kayıt GNOME Keyring'e taşındı ve her biri karşılaştırılarak doğrulandı. Giriş şifresiyle açılıyor.
- agentwm oturumu kendini `agentwm:GNOME` olarak tanıtıyor, böylece Chrome ve Claude anahtarlarını iki oturumda da GNOME Keyring'de buluyor.
- Henüz karşılığı olmayanlar: tam ekran (Meta+Shift+F), ekranı kapatma (Meta+Shift+P), duvar kâğıdı slaytı.

Elle denemen gerekenler:
1. Yeniden başlat, GDM'de agentwm'i seç ve gir. Chrome ve Claude'un oturumu açık gelmeli (şifre ya da yeniden giriş istememeli).
2. Mod+Alt+L ile kilitle, şifrenle aç.
3. Birkaç kısayolu dene: Meta+Q Chrome, Meta+Return Ptyxis, Meta+E Nautilus, Meta+D kapat, Meta+1..6 masaüstleri.
Bir şey bozulursa GDM'de GNOME'u seç.

### 5.11 Kaydırırken takılma

Neden: agentwm, bir program GPU ile çizdiği yeni kareyi gönderdiğinde, program çizimi bitirmeden o kareyi alıp ekrana çizmeye çalışıyordu. Ekranın çizimi programın GPU işini beklediği için ekran yenilemesi kaçıyor, kare atlanıyordu. Chrome ve Claude gibi uygulamalarda kaydırırken bu takılma olarak görünüyordu. agentwm artık bir kareyi program çizimi bitirince alıyor (KWin ve niri'nin yaptığı gibi).

Kanıt: bütün testler geçiyor; iç içe agentwm'de GPU ile çizen bir GTK uygulaması düzgün görünüyor. Akıcılığın kendisi ancak gerçek ekranda görülebiliyor.

Elle denemen gereken: çıkış yapıp agentwm'e yeniden gir, Chrome'da ve Claude'da uzun bir sayfayı dokunmatik yüzeyle ve fareyle kaydır.

Ayrı bir bulgu: çalışma alanı değiştirirken gizli bir pencere yaklaşık 140 ms çizilemiyor (günlükte "import for wrong devices"). Kaydırmayla ilgisi yok, sonra bakılacak.

### 5.12 Kaydırırken takılma (ikinci düzeltme)

İlk düzeltmeden sonra takılma sürdü. agentwm'in çizim döngüsü niri'ninkiyle adım adım karşılaştırıldı, üç fark bulundu:

- agentwm `wp_presentation` protokolünü sunmuyordu. Chrome ve Electron uygulamaları ekranın yenilenme hızını ve karenin ekrana çıktığı anı bu protokolden öğreniyor. Bilgi gelmeyince 60 Hz varsayıyorlar. Laptop ekranı 144 Hz olduğu için kareler düzensiz aralıklarla değişiyordu (bir 2, bir 3 yenilemede bir). Artık her kare ekrana çıkınca programa gerçek zaman ve yenilenme süresi bildiriliyor.
- Yeni kare yokken agentwm, ekranın yenilenme anına hizalı olmayan bir zamanlayıcıyla yeniden deniyordu. Program yeni kareyi gönderdiğinde de bu zamanlayıcıyı bekliyordu. Artık zamanlayıcı bir sonraki yenilenme anına kuruluyor. Program yeni kare gönderdiğinde ya da fare oynadığında ekran hemen çiziliyor.
- Programlara "sıradaki kareyi çiz" sinyali bir yenilemede birden fazla kez gidebiliyordu. Artık her yenilemede en fazla bir kez gidiyor (niri'nin yaptığı gibi).

Kanıt: bütün testler geçiyor. Yeni bir test, programın karesinin ekrana çıktığını ve ekranın yenilenme süresini öğrendiğini gösteriyor. Zamanlayıcının bir sonraki yenilenme anına denk geldiği birim testlerle doğrulandı. Gerçek ekran yolu iç içe çalıştırmada denenemiyor.

Elle denemen gereken: çıkış yapıp (Meta+Shift+E) agentwm'e yeniden gir. Chrome'da ve Claude'da uzun bir sayfayı kaydır, fareyi hızlıca gezdir.

Not: bu sürümü sisteme kurarken NixOS çalışan agentwm oturumunu yeniden başlattı ve açık programlar kapandı. agentwm'in servis dosyasına `X-RestartIfChanged=false` eklendi. Bundan sonra sistem güncellemeleri oturuma dokunmuyor; yeni agentwm bir sonraki girişte devreye giriyor.

### 5.13 Çizim yolunun niri ve Smithay anvil ile karşılaştırılması

Kaydırma düzeldikten sonra agentwm'in ekrana çizim yolu baştan sona niri ve Smithay'in örnek compositor'ı anvil ile karşılaştırıldı. Bulunan farklar ve yapılanlar:

- **Boşta da çiziyordu.** agentwm ekranı saniyede 144 kez yokluyor, boştayken bile bir çekirdeğin yaklaşık %6'sını harcıyordu. Artık yalnızca bir şey değişince çiziyor: bir programın isteği, klavye/fare, `agentwm msg` istekleri, ayar değişikliği, ekran takılması. Animasyon, hareketli imleç ya da süreli bir bildirim varsa onlar bitene kadar her yenilemede çiziyor. niri de böyle çalışıyor. Pil ömrüne etki etmesi beklenir.
- **Gizli pencereler hiç "çiz" sinyali almıyordu.** Başka çalışma alanındaki bir oyun ya da video bu yüzden tamamen donabiliyordu. Artık ekranda görünen pencereler her yenilemede, görünmeyenler saniyede yaklaşık bir sinyal alıyor (niri gibi). Ajan ekranlarındaki pencereler kullanıcı ekranının hızında sinyal almıyor.
- **Explicit sync (linux-drm-syncobj-v1) yoktu.** NVIDIA ile çalışan oyunlar ve Vulkan uygulamaları bu protokolle karelerin ne zaman hazır olduğunu bildiriyor. Artık destekleniyor (anvil'deki gibi).
- **Pencere başına format önerisi (dmabuf feedback) yoktu.** Ekranı kaplayan bir video ya da oyun artık doğrudan ekrana verilebilecek formatı seçebiliyor; agentwm onu kopyalamadan gösterebiliyor.
- **Overlay katmanları kapatıldı.** niri, bazı makinelerde yarardan çok zarar verdikleri için bunları kapalı tutuyor; agentwm de artık öyle. İmleç katmanı ve tam ekran doğrudan gösterim açık.
- **Bir hata yolunda çizim döngüsü kalıcı durabiliyordu.** Artık her hatadan sonra bir sonraki yenilemede yeniden deneniyor. Gerekirse karenin GPU'da bitmesi bekleniyor.
- **Gece ışığı TTY değiştirince kayboluyordu.** Artık geri dönünce yeniden uygulanıyor.

Kanıt: bütün testler geçiyor. Yeni bir test, görünen bir programın her yenilemede bir, gizli çalışma alanındakinin saniyede yaklaşık bir sinyal aldığını gösteriyor. Testlerde kullanılan ekransız agentwm de artık aynı kurallarla çiziyor. Gerçek ekran yolu iç içe çalıştırmada denenemiyor.

Elle denemen gereken: çıkış yapıp (Meta+Shift+E) agentwm'e yeniden gir ve her zamanki gibi kullan. Ekranın bir yerinin güncellenmeden kaldığını görürsen (eski bir görüntü, fare oynatınca düzelen bir şey) söyle.

### 5.14 Kullanılan düzenler listesi ve sadeleşen kısayollar

- Ayarda `[layout] enabled = [...]` ile kullanılacak düzenler sırasıyla yazılıyor. Mod+N sonrakine, Mod+Shift+N öncekine geçiyor; listede olmayan düzenler seçilemiyor. Liste yazılmazsa altısı da kullanılıyor. `layout.default` ve `workspaces.layouts` listedekilerden olmalı, yoksa ayar hata veriyor. Ajan ekranları bu listeden etkilenmiyor.
- Düzenlerin tek tek tuşları (Mod+S, Mod+T, Mod+V, Mod+M, Mod+W, Mod+O) kaldırıldı. Geri al Mod+Z, yinele Mod+Shift+Z.

Kanıt: listenin dışına çıkılmadığını, sıranın doğru döndüğünü ve ajan ekranlarının etkilenmediğini gösteren yeni testler; Alt+Shift klavye değiştirme seçeneğiyle Mod+N / Mod+Shift+N'nin çalıştığını gösteren iç içe test.

Elle denemen gereken: yeniden girişten sonra Mod+N ve Mod+Shift+N ile düzenler arasında dolaş; listeyi değiştirip kaydedince hemen geçerli oluyor mu bak.

### 5.15 Tam ekran

- Mod+Shift+F odaktaki pencereyi tam ekran yapıyor, tekrar basınca geri alıyor. Pencere ekranın tamamını, panelin (Waybar) üstü dahil kaplıyor; aynı ekrandaki diğer pencereler gizleniyor, tam ekran programın açtığı pencereler (iletişim kutuları) görünmeye devam ediyor.
- Programlar da kendileri isteyebiliyor: Chrome'da F11, videoyu tam ekran yapma, oyunlar. Önceden bu istek yok sayılıyordu.
- Başka bir pencereye odaklanınca (Mod+H/L ya da yeni bir pencere açılınca) tam ekran bitiyor.

Kanıt: iç içe testte pencere tuşla ve kendi isteğiyle ekranın tamamını kaplıyor, diğer pencere gizleniyor, ekran görüntüsünde köşe pencerenin rengi, odak değişince tam ekran bitiyor. Panelin altta kalması testte denenmedi (test ortamında panel yok).

Elle denemen gereken: yeniden girişten sonra Mod+Shift+F'ye bas, Waybar'ın da kapandığına bak; Chrome'da F11 ve bir videoyu tam ekran yapmayı dene.

### 5.16 Üç parmakla kaydırırken ortaya sıçrama

Üç parmakla pencereyi sağ kenara kaydırıp bırakınca, ters yöne çekmeye başlar başlamaz pencere bir anda ortaya sıçrıyordu. Nedeni: hareket sırasında görünüm dar bir aralıkta tutuluyordu, bırakınca oturduğu sağ kenar ise bu aralığın dışındaydı. niri'deki gibi artık hareket sırasında sınır yok; sınır yalnızca bırakınca oturulacak noktayı seçerken uygulanıyor. Ayrıca kaydırıp bıraktığın yer, ortalanmış bir pencere gibi, sonraki bir tuşla kenara geri çekilmiyor.

Kanıt: tek pencereyi sağ kenara kaydırıp geri çeken yeni test, pencerenin yalnızca parmak kadar kaydığını gösteriyor.

Elle denemen gereken: yeniden girişten sonra videodaki hareketi tekrarla.

### 5.17 Küçük düzeltmeler

- Programlar (ajanlarınki de) artık ev klasöründe başlıyor; önceden agentwm'in kendi klasöründe başlıyordu.
- Ekrandaki yazılar Türkçe: ajan izin sorusu, "bunu sen yap" adımı, ajanları durdurma, ekran devralma ve ayar bildirimleri. Ayar hatasının ayrıntısı İngilizce kalıyor.
- İki ajan aynı anda deneniyor: yeni bir test iki ajanı (claude ve codex) aynı anda çalıştırıyor. Her biri yalnızca kendi ekranını ve penceresini görüyor; aynı anda yazdıklarında her pencereye yalnızca kendi ajanının tuşları gidiyor; birinin düzen değişikliği diğerinin ekranına dokunmuyor; durdurma tuşu ikisini birden durduruyor. İkinci bir ajanı Claude Code'a eklemek için ayarda `[agents] names`'e adını ve Claude Code'a `agentwm mcp --agent AD` girdisini eklemek yeterli.

Kanıt: bütün testler geçiyor; izin sorusunun ekran görüntüsünde Türkçe karakterler düzgün.

Elle denemen gereken: yok; bir ajan izin istediğinde sorunun Türkçe geldiğini göreceksin.

### 5.18 Ekranı kapatma, HDMI ve çalışma alanı değişirken boşluk

- Ekranı kapatma: Mod+Shift+P ekranları kapatıyor (`power-off-monitors`). Bir tuşa basmak, tıklamak, fareyi ya da dokunmatik yüzeyi oynatmak ekranları geri açıyor; tuşu bırakmak açmıyor, yani kapatan tuş ekranı hemen geri açmıyor. Ekranlar kapalıyken hiçbir şey çizilmiyor, programlar saniyede bir kare sinyali alıyor. Ajanlar bu eylemi kullanamıyor.
- HDMI: ikinci ekran kartına (bu dizüstünde NVIDIA) bağlı ekranlar artık kullanılıyor. Her şey Intel kartta çiziliyor, NVIDIA'ya bağlı ekrana kopyası gidiyor (niri'nin yolu). NVIDIA kartı yalnızca ona bağlı bir ekran kullanılırken açık tutuluyor; HDMI takılı değilken uyuyabiliyor.
- Boşluk: kapanan pencerenin görüntüsü artık programın sonradan sildiği yüzeylere bağlı değil. Günlükteki "import for wrong devices" uyarısı ve pencerenin bir an boş görünmesi bundan geliyordu.

Kanıt: ekran kapatma için iç içe test (kapalıyken saniyede ~1 kare, fare hareketiyle 60 kareye dönüş). HDMI ve boşluk düzeltmesi yalnızca gerçek ekranda denenebiliyor; bütün testler geçiyor.

Elle denemen gerekenler (yeniden giriş yaptıktan sonra):
1. Mod+Shift+P'ye bas: ekran kararmalı; fareyi oynatınca geri gelmeli.
2. HDMI'ya bir monitör tak: birkaç saniye içinde görüntü gelmeli, dizüstü ekranının yanına eklenmeli. Çıkarınca pencereler dizüstü ekranına dönmeli.
3. Chrome açıkken çalışma alanları arasında birkaç kez geç ve bir pencereyi kapat: bir an boş görünen pencere olmamalı.

### 5.19 Küçülemeyen pencereler düzenlerden taşmıyor

- Düzenler artık her pencerenin en küçük boyunu biliyor (GNOME/libadwaita pencereleri en az yaklaşık 360x294 istiyor). Master, dwindle, kaydırma ve şerit düzenleri pencereler arasındaki sınırı, sığdığı sürece her pencere en küçük boyunu alacak şekilde kaydırıyor.
- Master düzeninde yığın tek sütuna sığmayınca yan yana ikinci, gerekirse üçüncü sütuna geçiyor. 1920x1080 ekranda 7 GNOME penceresi: solda ana pencere, sağda 3'erli iki sütun. Sağ/sol odak aynı sıradaki komşu sütuna gidiyor, yukarı/aşağı yığın boyunca ilerliyor.
- Hiçbir şekilde sığmadığında (örneğin ekrandan uzun bir pencerede) pencere kendi yerine kırpılıyor: komşusunun üstüne ya da ekran kenarındaki boşluğa taşmıyor, kırpılan kısmı fareyi de almıyor.

Kanıt: bütün düzenler için en küçük boyutların korunduğunu ve pencerelerin üst üste binmediğini gösteren özellik testleri; iç içe çalıştırmada 1920x1080 ekranda 7 pencerelik ekran görüntüsü (yığın iki sütun); kırpmanın gerçek çizimde çalıştığını gösteren test (kırpma kapatılınca kırılıyor).

Elle denemen gereken: yeniden girişten sonra master düzeninde 6-7 Konsol penceresi aç; hepsi tam görünmeli, yığın iki sütun olmalı.

### 5.20 Görünüm: köşeler, kenar, gölge, tema, duvar kağıdı, efektler

Hepsi `config.toml`'da, kaydedince hemen uygulanıyor. Varsayılan ayarda (`agentwm-config/src/default.toml`) her birinin açıklaması var.

- `[decoration]`: köşe yarıçapı (`corner_radius`, varsayılan 10); odaklı pencerenin etrafında, boşlukta çizilen kenar (`[decoration.border]`: kalınlık, tek renk ya da `gradient = true` ile renk geçişi, odaksız pencereler için ayrı renk); gölge (`[decoration.shadow]`: yumuşaklık, yayılma, kayma, odaklı/odaksız renk). Döşenmiş pencerelerin gölgesi yalnızca arka plana, yüzen pencerelerinki alttaki pencerelere düşüyor. Odaklı ve odaksız pencere saydamlığı (`active_opacity`, `inactive_opacity`) ve odaksız pencereleri karartma (`dim_inactive`).
- Kurallarla programa göre: `corner_radius`, `border = false`, `shadow = false`, `opacity`.
- `[theme]`: hazır temalar (agentwm, tokyo-night, catppuccin-mocha, catppuccin-latte, gruvbox-dark, gruvbox-light, nord, rose-pine, dracula, everforest, solarized-light). Vurgu rengi kenarı ve yapıştırma önizlemesini, arka plan rengi pencerelerin arkasını, ajan rengi ajan çerçevelerini boyuyor; her biri tek tek değiştirilebilir. Oturum olarak açıldığında açık/koyu tercihi, en yakın GNOME vurgu rengi, GTK, simge ve imleç temaları GNOME ayarlarına yazılıyor; GTK bunları okuyor, Qt, tarayıcılar ve Electron programları portal üzerinden alıyor.
- `[cursor]`: imleç teması ve boyutu (agentwm'in başlattığı programlara da gidiyor), yazarken gizleme, bir süre kıpırdamayınca gizleme.
- `[background]`: duvar kağıdı (PNG, JPEG, WebP, JPEG XL; GNOME'un kendi duvar kağıtları JPEG XL), ekranı doldurma biçimi (fill, fit, stretch, center, tile). Saydam pencereler ve `blur_layers`'taki paneller (varsayılan waybar) arkasındaki duvar kağıdını bulanık gösteriyor.
- Açılma ve kapanma: `style = "shader"` ile hazır efektler (dissolve, wipe, pixelate) ya da kendi GLSL dosyan.
- Kapanan pencereler animasyon boyunca yuvarlak köşelerini koruyor; önceden köşeler kareleşiyor ve GTK'nin kendi gölgesi görünüyordu.
- Varsayılan terminal kısayolu (Mod+Return) Konsole yerine Ptyxis açıyor; senin ayarın zaten öyleydi.

Kanıt: iç içe testler kenar renklerini, yuvarlak köşeleri, gölgenin nereye düştüğünü, kuralla kapatmayı, karartma ve saydamlığı, temanın canlı değişmesini, duvar kağıdını ve saydam pencerenin arkasındaki bulanık duvar kağıdını, açılma efektlerini (hazır ve dosyadan) piksel piksel denetliyor. Ekran görüntüleri sohbette. Panellerin arkasındaki bulanıklık ve imleç gizleme iç içe denenemiyor.

Elle denemen gerekenler (yeniden girişten sonra):
1. Pencerelerin köşeleri yuvarlak, odaklı pencerenin etrafında mavi bir kenar ve hafif gölge görünmeli; Konsol ve Chrome'da köşede tuhaf bir boşluk ya da kesik olmamalı.
2. `config.toml`'a `[theme]` altında `preset = "catppuccin-mocha"` yaz, kaydet: kenar rengi hemen değişmeli; GTK programları (Nautilus gibi) yeniden açılınca koyu kalmalı.
3. `[background]` altında `image = "/run/current-system/sw/share/backgrounds/gnome/adwaita-d.jxl"` ve `[decoration]` altında `inactive_opacity = 0.85` dene: odaksız pencerelerin arkasında bulanık duvar kağıdı görünmeli. Waybar saydamsa arkası da bulanık olmalı.
4. İstersen `[cursor]` altında `hide_when_typing = true`: yazarken imleç kaybolmalı, fare oynayınca geri gelmeli.

### 5.21 Ajan için "neler değişti" aracı ve menüleri beklemek

- Yeni MCP aracı `screen_changes`: ajan bir şey yaptıktan sonra bütün ekranı yeniden almak yerine son bakışından beri değişen yerleri alıyor; her biri küçük bir görüntü, ekrandaki yeri ve üstünde durduğu pencereyle. Hiçbir şey değişmediyse yalnızca bunu söylüyor, ekranın çoğu değiştiyse bütün ekranı veriyor. Bir menü açıldığında ajana 1280x800'lük ekran yerine yalnızca menünün olduğu küçük parça gidiyor; ajanın harcadığı token ve süre buna göre azalıyor. Ajana verilen talimatlar da bu aracı anlatıyor.
- Hata düzeltmesi: bir programın açılır menüsü çizilirken pencere "boşta" sayılmaya devam ediyordu; `wait_for_idle` menünün çizilmesini beklemeden dönebiliyordu. Artık menünün çizimi penceresinin çizimi sayılıyor.

Kanıt: karşılaştırmanın birim testleri (her değişen piksel bir parçanın içinde, parçalar birbirine değmiyor, 300 rastgele durum); iç içe çalıştırmada ajanın bir menü açıp yalnızca menüyü içeren küçük parçayı aldığı test; menü çizilince pencerenin boşta sayılmadığını gösteren test (düzeltme kaldırılınca kırılıyor).

Elle denemen gereken bir şey yok.

### 5.22 İzinleri görme, geri alma ve süreli izin

- İzin sorusunun cevapları artık süreye göre sıralı: `1` bir kez, `2` 10 dakika (yeni), `3` bu oturumda, `4` her zaman, `Esc` hayır. Önceden "bu oturumda" 2, "her zaman" 3'tü. 10 dakikalık izin dosyaya yazılmıyor, süresi dolunca ajana yeniden soruluyor.
- İzinleri görmek: `agentwm msg permissions` (süreli izinlerde kalan saniye). Ekrandaki liste (önce `Mod+Ctrl+A`) 5.27'deki genel bakışla birlikte kaldırıldı.
- `Mod+Ctrl+Shift+A`: bütün ajanların bütün izinlerini geri alıyor, `permissions.toml`'daki "her zaman" cevapları dahil.
- Komut satırından: `agentwm msg permissions` listeliyor; `agentwm msg revoke claude` bir ajanın, `agentwm msg revoke claude --target firefox` yalnızca bir uygulama için verilenleri geri alıyor.
- Ajan yalnızca kendi izinlerini görebiliyor ve yalnızca kendi izinlerinden vazgeçebiliyor; başka bir ajanın izinlerine dokunamıyor, iki kısayolu da çalıştıramıyor.
- Bilinen sınır: ajana daha önce senin bir pencerenin erişilebilirlik ağacı için izin verildiyse, geri alma yeni istekleri durduruyor ama ajanın o ana kadar açtığı erişilebilirlik bağlantısını kesmiyor.

Kanıt: süreli iznin dolduğunu, listeyi ve geri almayı denetleyen birim testleri; ajanın başkasının izinlerine dokunamadığını gösteren birim testi; iç içe çalıştırmada soru, 10 dakikalık cevap, liste (ekran görüntüsü sohbette), seçerek ve toptan geri alma, dosyanın güncellenmesi.

Elle denemen gereken: bir ajan senin masaüstünde izin isterken `2`ye bas, sonra `Mod+Ctrl+A` ile listede "10 dakika daha" yazdığını gör; `Mod+Ctrl+Shift+A` ile geri al.

### 5.23 Ajan için erişilebilirlik ağacının farkı

- `ui_tree` ve `user_ui_tree` araçlarına `changes` seçeneği eklendi: ajan bir işlemden sonra pencerenin bütün ağacını yeniden okumak yerine son bakışından beri eklenen (`+`), değişen (`~`) ve kaybolan (`-`) öğeleri alıyor. Hiçbir şey değişmediyse yalnızca bunu söylüyor. Öğeler numaralarıyla tanınıyor, bu yüzden bir öğenin yalnızca girintisi değiştiyse değişmiş sayılmıyor.

Kanıt: farkın birim testi; iç içe çalıştırmada GTK demo uygulamasına yazı yazıldıktan sonra farkın yalnızca metin kutusunu, imleç durumunu ve durum çubuğundaki yeni etiketi verdiği, ikinci bakışta "değişmedi" dediği test.

Elle denemen gereken bir şey yok.

### 5.24 Ayar dosyasına başka dosya ekleme (include)

- `config.toml`'un başına `include = ["theme.toml"]` yazınca o dosya önce okunuyor; `config.toml`'daki ayarlar onun üstüne geliyor. Böylece temayı, kuralları ya da kısayolları ayrı dosyalarda tutup paylaşabilirsin. Yollar dosyanın bulunduğu klasöre göre; `~/` de olur. Eklenen dosya kendisi de başka dosya ekleyebilir.
- `[[rules]]` gibi tekrarlanan bölümler birleşiyor: iki dosyadaki kuralların hepsi geçerli. Diğer ayarlarda ekleyen dosya kazanıyor.
- Eklenen dosyayı kaydetmek de ayarları hemen uyguluyor. Eklenen dosyada bir hata varsa ekranda o dosyanın adıyla gösteriliyor; kendini ekleyen dosyalar ve bulunamayan dosyalar da hata veriyor.

Kanıt: birleştirme, kuralların toplanması, iç içe ekleme, hata durumları için birim testleri; iç içe çalıştırmada tema ayrı bir dosyaya taşınıp o dosya değiştirildiğinde renklerin canlı değiştiğini gösteren test.

Elle denemen gereken: istersen temayı `~/.config/agentwm/theme.toml`'a taşı, `config.toml`'a `include = ["theme.toml"]` yaz; tema aynı kalmalı.

### 5.25 Ajan oturumunu sonradan izleme

- Ajanın yaptığı her işlemden kısa bir süre sonra (çeyrek saniye) kendi ekranının yarı boyutta bir resmi alınıyor. Ekran değişmediyse yeni resim yazılmıyor. Bunlar işlem günlüğüyle birlikte `~/.local/state/agentwm/replays/<ajan>/<başlangıç>/` klasörüne gidiyor. Her agentwm çalıştırması bir oturum; ajan başına son 10 oturum kalıyor.
- Klasördeki `index.html` tarayıcıda açılınca oturum film gibi oynuyor: Oynat düğmesi, kaydırma çubuğu, sağda adım listesi (başarısız adımlar kırmızı), altta o adımın ayrıntısı ve sonucu. Sol/sağ ok tuşları adım adım, boşluk tuşu oynatıp durduruyor.
- `Mod+Ctrl+P`: önizlemedeki ajanın, önizleme yoksa en son bir şey yapan ajanın bu oturumunu tarayıcıda açıyor. `agentwm msg replay claude` sayfanın yolunu yazıyor.
- Yalnızca ajanın kendi ekranı kaydediliyor, senin ekranın değil. Ajanlar bu sayfaya socket üzerinden ulaşamıyor.

Kanıt: oturum klasörü, aynı resmin bir kez yazılması, eski oturumların silinmesi ve sayfaya işlem metninin güvenle konması için birim testleri; iç içe çalıştırmada ajanın program açıp tıkladığı ve başarısız bir işlem yaptığı oturumun sayfasında bütün adımların olduğu ve son resimde ajanın penceresinin göründüğü test; sayfanın Chrome'daki görüntüsü sohbette.

Elle denemen gereken: bir ajana küçük bir iş yaptır, sonra `Mod+Ctrl+P`'ye bas; tarayıcıda oturum açılmalı ve Oynat ile adımlar ilerlemeli.

### 5.26 Ekran paylaşımı göstergesi ve durdurma

- Bir program ekranını ya da bir pencereni bir buçuk saniyeden uzun paylaştığında (Discord, tarayıcıda ekran paylaşımı, ekran kaydı) her ekranının sağ üst köşesinde kırmızı bir etiket çıkıyor: "Ekran paylaşılıyor: …". Tarayıcı ve Discord portal üzerinden paylaştığı için etikette "portal üzerinden bir program" yazıyor. Tek kare alan ekran görüntüleri etiket çıkarmıyor.
- `Mod+Ctrl+S` bütün paylaşımları durduruyor; paylaşan program paylaşımın bittiğini görüyor. `agentwm msg casts` kimin neyi paylaştığını yazıyor. Ajanlar bu listeyi göremiyor, durduramıyor.
- Etiket yalnızca sana görünüyor: paylaşılan görüntüye ve programların aldığı ekran görüntülerine girmiyor.
- Sınır: eski yöntem wlr-screencopy ile kayıt yapan programlar (eski OBS eklentileri, wf-recorder) etiket çıkarmıyor; portal ve yeni araçlar yeni yöntemi kullanıyor.

Kanıt: iç içe çalıştırmada ekranı paylaşan bir test programının listelendiği, köşede kırmızı etiketin çıktığı (ekran görüntüsü sohbette), kısa süreli yakalamanın sayılmadığı, durdurma tuşundan sonra programın durduğunu duyduğu ve etiketin kalktığı test.

Elle denemen gereken: Discord'da ya da tarayıcıda ekranını paylaş; köşede kırmızı etiket çıkmalı. `Mod+Ctrl+S`'ye bas: paylaşım durmalı, etiket kalkmalı.

### 5.27 Ajanlara genel bakış (kaldırıldı)

Kullanıcı denedi ve gerek olmadığına karar verdi (2026-12-12); `Mod+Ctrl+A` ve `show-agents` kaldırıldı. Aşağısı yalnızca kayıt için.

- `Mod+Ctrl+A` 10 saniye boyunca her ajan için bir satır gösteriyor: çalışabiliyor mu, durduruldu mu, ekranı sende mi; ekranında hangi programlar açık; son yaptığı işlem ve ne kadar önce; altında senin masaüstündeki izinleri. En altta ilgili kısayollar (ekranını gör, durdur, oturumu izle, izinleri geri al) yazıyor.
- 5.22'deki izin listesi bu genel bakışın içine taşındı; eylemin adı `show-agents` oldu.
- Sınır: bilgi bir anlık; açıkken değişmiyor. Genel bakışı ajanın ekranının küçük canlı görüntüleriyle bir arada gösteren daha büyük bir ekran (yol haritasında Aşama 8'deki genel bakış) ayrı bir iş.

Kanıt: iç içe çalıştırmada genel bakışın ajanın durumunu, ekranındaki pencereyi ve izinlerini gösterdiği test ve ekran görüntüsü (sohbette).

Elle denemen gereken: bir ajan çalışırken `Mod+Ctrl+A`'ya bas.

### 5.28 Canlı önizlemeli Alt-Tab (niri'deki gibi)

niri'nin "recent windows" seçicisinin mantığı uyarlandı (niri 87b8944, `src/ui/mru.rs`).

- `Alt+Tab` (ya da `Mod+Tab`): pencereler en son kullandığın sırayla. Hızlıca basıp bırakınca bir önceki pencereye geçiyor; bir daha basınca geri dönüyor. Tuşu basılı tutunca 150 ms sonra seçici açılıyor: ekran kararıyor, ortada bütün pencerelerin canlı küçük görüntüleri (video oynuyorsa orada da oynuyor), altlarında başlıkları, seçili olanın arkası gri.
- Basılıyken: `Tab` ve `Shift+Tab` ileri/geri, ok tuşları ve `h`/`l` de öyle; `Home`/`End` ilk ve son; `Enter` ya da boşluk geçer; `Esc` vazgeçer; `q` seçili pencereyi kapatır; `a` bütün pencereler, `w` yalnızca bu çalışma alanı, `o` yalnızca bu ekran, `s` bu üçü arasında dolaşır. Bir önizlemenin üstüne fareyle gelmek onu seçer, tıklamak oraya geçer.
- Tuşu (bütün değiştirici tuşları) bırakınca seçilen pencereye geçiyor; başka çalışma alanındaysa o çalışma alanı açılıyor.
- `Alt` + Tab'ın üstündeki tuş (Türkçe klavyede `"` / `é` tuşu, İngilizcede `` ` ``): yalnızca seçili uygulamanın pencereleri (örneğin yalnızca Chrome pencereleri). İki düzen için de bağlı.
- Senin ayarındaki gibi Alt+Shift ile klavye düzeni değişirken de çalışıyor: Alt+Shift+Tab seçiciyi kapatmıyor, Alt bırakılınca geçiyor (düzen eski haline dönüyor).
- niri'deki gibi bir pencere ancak odakta 0,75 saniye kalınca ya da içine bir tuşa basılınca "kullanıldı" sayılıyor; yön tuşlarıyla üstünden geçtiğin pencereler sırayı bozmuyor.
- Ajanların pencereleri listede yok.
- niri'den farkı: animasyonlar (açılıp kapanma, kayma) yok; önizlemelerin köşeleri yuvarlanmıyor.

Kanıt: seçim mantığının birim testleri ve niri'deki gibi rastgele işlem testi; tr,us düzeni ve Alt+Shift ile düzen değiştirmeyle Alt+Shift+Tab ve Türkçe klavyedeki tuşla aynı uygulama süzgecinin iç içe testi (seçili pencere her zaman görünenlerden biri); iç içe çalıştırmada hızlı Alt+Tab ile geçip geri dönme, basılı tutunca karartma ve üç pencerenin canlı önizlemesi (ekran görüntüsü sohbette), Esc ile vazgeçme, başka çalışma alanındaki pencereye geçme, `q` ile kapatma.

Elle denemen gerekenler: birkaç pencere açıp `Alt+Tab`'ı dene; hızlı basınca iki pencere arasında gidip gelmeli, basılı tutunca seçici açılmalı; birkaç Chrome penceresiyle `Alt` + `"` tuşunu dene.

## Aşama 6: Ajan özellikleri derinleşiyor

### 6.1 Olay akışı

- Ajan artık ekranında olanları sormadan öğrenebiliyor: yeni MCP aracı `events`, son çağrıdan beri açılan ve kapanan pencereleri, değişen başlıkları, başka çalışma alanına taşınan pencereleri, odak ve çalışma alanı değişikliklerini veriyor. `wait_ms` ile bir sonraki olayı bekliyor; örneğin bir kaydetme penceresinin açılmasını `list_windows`'u tekrar tekrar çağırmadan bekleyebiliyor.
- `agentwm msg events` aynı olayları JSON satırları olarak yazıyor (senin panel betiklerin için de kullanılabilir).
- Ajan yalnızca kendi ekranının olaylarını alıyor; senin pencerelerinin açılıp kapandığını göremiyor. Ajanın başlattığı bir program `agentwm msg events` çalıştırsa da aynı.
- CI düzeltmesi: headless arka uç GPU ile çizmeye başladığından beri CI makinesinde (GPU'su yok) bütün iç içe testler açılamıyordu; artık CI geliştirme ortamındaki Mesa'nın yazılımla çizimini kullanıyor. Yavaş CI makinesi için MCP test istemcisi cevabı daha uzun bekliyor.

Kanıt: olay farkının birim testleri; iç içe çalıştırmada kullanıcının olayları duyduğu, ajanın kendi penceresinin açılışını kendi koordinatlarıyla aldığı, ajanın ve ajanın programının kullanıcının pencerelerini duymadığı test (ajan süzgeci kapatılınca kırılıyor); bütün testler yazılımla çizimle de geçiyor.

Elle denemen gereken bir şey yok.

### 6.2 Bildirim araçları

- `send_notification`: ajan sana gerçek bir masaüstü bildirimi gönderiyor; bildirim, bildirim listende "agentwm: claude" adıyla kalıyor. (`notify_user` yalnızca bir an görünen afişti; o da duruyor.)
- `user_notifications`: ajan programların sana gönderdiği son bildirimleri (uygulama, başlık, metin, saat) okuyabiliyor; ama yalnızca izinle. İzin sorusunda yeni bir hedef var: "programların sana gönderdiği bildirimleri okumak". Masaüstünü görme izni bildirimleri kapsamıyor; ayrıca soruluyor.
- agentwm bildirimleri oturum veriyolunda kendisi dinliyor, son 50'sini tutuyor; bu yüzden hangi bildirim programını kullandığın fark etmiyor (şimdi swaync, ileride kendi shell'imiz). Bildirimler `agentwm msg events` akışına da düşüyor; ajanların olay akışına düşmüyor.
- `agentwm msg revoke claude --target notifications` bu izni geri alıyor.

Kanıt: izin birim testleri (masaüstü izni bildirimleri ve panoyu kapsamıyor); iç içe çalıştırmada testin kendi D-Bus oturumu ve sahte bildirim sunucusuyla: bir programın bildirimi kullanıcının olaylarına düşüyor, ajanınkine düşmüyor; izinli ajan okuyabiliyor (Türkçe metin dahil); ajanın bildirimi sunucuya "agentwm: claude" adıyla ulaşıyor.

Elle denemen gereken: bir ajana "bana bildirim gönder" de; bildirim listende görünmeli.

### 6.3 Dosya seçici aracı

- Yeni MCP aracı `choose_file`: ajanın programı "Aç" ya da "Kaydet" penceresi açtığında ajan klasörlerde tek tek tıklamak yerine dosya yolunu veriyor; araç yolu pencereye yazıp onaylıyor ve pencerenin kapandığını bekliyor. `~/` ile başlayan yolları da anlıyor. Pencere kapanmazsa (örneğin "üzerine yazılsın mı?" sorusu) bunu söylüyor.
- Tasarım kararı: ajanın programlarının kendi D-Bus oturumunda portal yok; programlar kendi araç takımlarının dosya penceresini açıyor. Kendi portal arka ucumuzu yazmak yerine bu pencereyi doldurmak daha çok programda çalışıyor (Qt ve KDE programları portalı çoğu zaman kullanmıyor).
- Sınır: yalnızca GTK'nin dosya penceresiyle denendi; Qt ve KDE pencereleri aynı yolla (yolu yazıp Enter) çalışmalı ama test ortamında bu programlar yok.

Kanıt: iç içe çalıştırmada ajan GTK Print Editor'da File > Open ile dosya penceresini açıyor, `choose_file` ile yolu veriyor; pencere kapanıyor ve dosyanın içeriği programın metin kutusunda görünüyor. Göreli yol reddediliyor.

Elle denemen gereken bir şey yok.

### 6.4 Pano aracı

- `clipboard`: ajanın kendi panosu. Ajan ekranındaki programların kopyaladığını okuyabiliyor, kendi koyduğunu o programlara yapıştırabiliyor. Senin panona dokunmuyor.
- `user_clipboard`: senin panon; okumak ve yazmak ayrı izinler ("panonu okumak", "panonu okumak ve panona yazmak"). Örneğin ajan senden istediğin bir bağlantıyı panona koyabiliyor, sen yapıştırıyorsun.
- Yalnızca metin. Panoyu tutan program 0,5 saniyede vermezse araç bunu söylüyor.
- Not: ajanın kabuk komutları hâlâ senin hesabınla çalışıyor; bu izin kurallara uyan ajanlar için. Gerçek koruma Aşama 9'daki yalıtımla.

Kanıt: iç içe çalıştırmada ajan kendi panosuna Türkçe metin koyup GTK Print Editor'a Ctrl+V ile yapıştırıyor; editörde kopyalananı okuyor; kullanıcının panosu ayrı (ajanın kopyaladığı orada yok); izinle kullanıcının panosuna yazıp geri okuyor, bu sırada ajanın panosu değişmiyor.

Elle denemen gereken: bir ajana "panoma şunu koy" de ve izin sorusuna evet de; sonra kendi bir pencerende Ctrl+V ile yapıştır.

**Aşama 6 bitti.** Olay akışı, bildirim, dosya seçici ve pano araçları yapıldı. Onaylarsan (ya da "devam et" dersen) `stage-6` etiketlenip Aşama 7'ye (kendi shell'imiz) geçilecek.

### Aşama 6 ajan deneme komutları

agentwm MCP'sine bağlı bir ajan oturumuna (Claude Code) sırayla yapıştır. Her birinin altında ne görmen gerektiği yazıyor.

1. Olay akışı:
   > agentwm'de kendi ekranında gnome-text-editor'ü başlat. Pencerenin açılmasını list_windows'u tekrar tekrar çağırmadan, events aracıyla bekle. Sonra aldığın olayları bana liste halinde göster.

   Beklenen: ajan `window-opened` (ve odak) olayını söylüyor; senin pencerelerinle ilgili bir olay listede yok.

2. Bildirim gönderme:
   > send_notification ile bana başlığı "Aşama 6 denemesi", metni "Bu bildirim ajandan geldi" olan bir bildirim gönder.

   Beklenen: bildirim ekranında beliriyor ve bildirim listende "agentwm: claude" adıyla kalıyor.

3. Bildirimleri okuma (izin sorusu):
   > user_notifications ile son bildirimlerimi oku ve bana hangi uygulamadan ne geldiğini özetle.

   Beklenen: ekranında "programların sana gönderdiği bildirimleri okumak" izni soruluyor. Evet dersen ajan 2. adımdaki bildirimi de listeliyor. Bir kez de "hayır" de: ajan izin verilmediğini söylemeli.

4. Dosya seçici:
   > Kendi ekranındaki Text Editor'a "agentwm dosya seçici denemesi" yaz, Ctrl+S ile kaydetme penceresini aç ve choose_file ile ~/agentwm-kaydet.txt olarak kaydet. Sonra dosyanın kaydedildiğini doğrula.

   Beklenen: ajan klasörlerde tıklamadan kaydediyor; ev klasöründe `agentwm-kaydet.txt` oluşuyor ve içinde o metin var.

5. Ajanın kendi panosu:
   > clipboard aracıyla kendi panona "ajan panosu: çğışöü" koy, Text Editor'da yeni bir satıra Ctrl+V ile yapıştır ve ekran görüntüsünü bana göster.

   Beklenen: metin Türkçe harfleriyle yapıştırılmış; senin panon değişmemiş (kendi bir pencerende Ctrl+V eskisini yapıştırır).

6. Senin panonu okuma (izin sorusu): önce kendi pencerelerinden birinde bir metni kopyala, sonra:
   > user_clipboard ile panomda ne olduğunu oku ve bana söyle.

   Beklenen: "panonu okumak" izni soruluyor; evet dersen kopyaladığın metni söylüyor.

7. Senin panona yazma (izin sorusu):
   > user_clipboard ile panoma "https://github.com/Drum3X/agentwm" koy.

   Beklenen: "panonu okumak ve panona yazmak" izni soruluyor; evet dedikten sonra kendi pencerende Ctrl+V bu bağlantıyı yapıştırıyor.

Sonra ajan penceresini kapatıp `agentwm msg revoke claude --target clipboard` ve `--target notifications` ile izinleri geri alabilirsin.

### 6.5 Hemen kapanan programlar

- `launch` artık başlattığı program bir saniye içinde kapanırsa bunu ajana söylüyor: program ya hata verdi ya da işi ekranda zaten açık olan kopyasına devretti (gnome-text-editor gibi tek kopya çalışan programlar). Cevapta ekrandaki pencereler ve `--new-window` gibi bir seçenek gerekebileceği yazıyor. Böylece ajan hiç açılmayacak bir pencereyi boşuna beklemiyor. Bedeli: `launch` cevabı bir saniye geç geliyor.

Kanıt: iç içe çalıştırmada hemen kapanan bir program için bu uyarı geliyor, açık kalan için gelmiyor.

Elle denemen gereken bir şey yok.

### 6.6 Ajanın D-Bus oturumu açılamazsa

- CI'da kalan iki testin sebebi bulundu: geçici klasörün yolu uzun olunca ajanın D-Bus soketinin yolu Linux'un sınırını (107 bayt) aşıyordu, ajanın kendi oturumu açılamıyordu. Soket artık daha kısa bir yolda.
- Daha önemli olanı: oturum açılamadığında agentwm ajanın programlarını sessizce senin D-Bus oturumuna bağlıyordu; parola kasaları ve senin programların oradan erişilebilir olurdu. Artık ajanın programları o durumda hiçbir oturuma bağlanmıyor. dbus-daemon'un hata mesajı da uyarıya yazılıyor.

Kanıt: iki test CI uzunluğundaki bir geçici yolla düzeltmeden önce kırılıyor, sonra geçiyor; yeni iç içe test dbus-daemon bulunamadığında ajanın programının senin oturumundaki bir servise ulaşamadığını gösteriyor (eski davranışta kırılıyor).

Elle denemen gereken bir şey yok.

## Aşama 7: Kendi shell'imiz ve cam motoru

### 7.1 Cam motoru (ilk parça)

- Yeni ortak crate `agentwm-gfx`: yuvarlak köşeli şekiller uzaklık alanlarıyla (SDF) tanımlanıyor; yakın şekiller yumuşakça birleşip aralarında boyun oluşturuyor (damla etkisi). Aynı matematik Rust'ta (testler ve ileride tıklama alanı için) ve GLSL'de (çizim için) var; shell de bunu kullanacak.
- Compositor cam adaları çiziyor: ada çizildiği anda altındaki ekranı kopyalıyor, kenarında mercek gibi içeri doğru büküyor, hafif buzlu ve renkli yapıyor, kenarına ışık vuruyor, kenarda hafif renk ayrışması var. Arkadaki gerçek görüntü bükülüyor (yalnızca duvar kağıdı değil, pencereler de).
- Şekiller yay animasyonlarıyla yer değiştiriyor; bir ada ötekinden çıkarken aradaki boyun uzayıp kopuyor, geri dönerken eriyip birleşiyor.
- Shell protokolü gelene kadar denemek için: `agentwm msg debug-glass demo` (üstte üç ada), `agentwm msg debug-glass demo-open` (ortadaki adadan bir kart çıkıyor; ikisi arasında gidip gelince damla animasyonu görünüyor), `agentwm msg debug-glass '[]'` (kaldırır).
- Henüz yok: döndürülmüş ekranlarda cam çizilmiyor; ayarlar (`[theme]` altında cam ayarları) ve compositor'ın kendi arayüzünün (Alt-Tab, izin soruları) cama geçmesi sırada.

Kanıt: şekil ve cam matematiğinin birim testleri (boyun yalnızca yakın şekiller arasında, yaklaştıkça düzgünce kalınlaşıyor, kenar içeri büküyor); iç içe çalıştırmada her pikselin rengi kendi koordinatını söyleyen bir duvar kağıdıyla: hiçbir şeyi değiştirmeyen cam altını birebir gösteriyor (kopya bir piksel bile kaymıyor; kopyayı 3 piksel kaydırınca test kırılıyor), gerçek camın ortası yalnızca renkleniyor, kenarı 20 piksel içeriyi gösteriyor, uzak iki ada ayrı, yakın iki ada boyunla birleşik.

Elle denemen gereken (gerçek ekranda, NVIDIA'da çalıştığını görmek için): bir terminalde `agentwm msg debug-glass demo` ve ardından `agentwm msg debug-glass demo-open` çalıştır, birkaç kez ikisi arasında gidip gel; adalar görünmeli, kart ortadaki adadan damla gibi çıkıp geri girmeli. Sonra `agentwm msg debug-glass '[]'`.

### 7.1a Duran adalar normal görünüyor

- Senin denemende ortadaki ada dururken şişkin ve yamuk görünüyordu; açılan kart ayrıldıktan sonra da ada ile kart birbirine doğru eğik kalıyordu. Sebep: şekilleri damla gibi birleştiren yumuşatma her zaman açıktı. Artık yalnızca şekiller hareket ederken açık; yerlerine son 48 pikselde yaklaşırken sönüyor. Duran her şekil kendi düzgün haline dönüyor; boyun yalnızca çıkarken ve girerken görünüyor.

Kanıt: birim testi (duran şekillerde yumuşatma sıfır; içine gizlenmiş şekil dış şekli değiştirmiyor); iç içe çalıştırmada duran iki yakın hap arasında boyun yok ve haplar şişmiyor (eski davranışta bu test kırılıyor); hareket eden hap yolda boyunla bağlanıyor, yerine oturunca bırakıyor.

Elle denemen gereken: yeniden girişten sonra `agentwm msg debug-glass demo`, ardından `demo-open`; ada ve kart dururken düzgün olmalı.

### 7.1b Yavaşlatılmış deneme

- `agentwm msg debug-glass demo` ve `demo-open` artık hareketi 4 kat yavaş oynatıyor, böylece damla anı net görünüyor. İstediğin hızı `--slow` ile verebilirsin: `--slow 8` daha da yavaş, `--slow 1` gerçek hız. Yalnızca camı etkiliyor; pencere animasyonları aynı kalıyor.

Kanıt: birim testi (yavaşlatılmış yay her an, normalinin dört katı zamandaki yerinde).

Elle denemen gereken: yeniden girişten sonra `demo` ve `demo-open` arasında gidip gel.

### 7.1c Apple'a yakın cam ve jöle hareketi (sürüyor)

- Kırılma fiziksel modelle: camın kenarı squircle biçiminde iniyor, ışık Snell yasasıyla (kırılma indisi 1.5) bükülüyor; bükülme kenarın tam ucunda ve düz ortada sıfır, kenar boyunca en büyük. Kırmızı ve mavi biraz farklı bükülüyor (renk ayrışması). Büyük cam daha kalın ve daha çok büküyor. Altında yumuşak gölge, içinden görünen biraz daha canlı renkli, ışık sol üstten geliyor ve karşı kenarda da hafif parlıyor.
- Hareket jöle gibi: şekiller yerlerine biraz geçip geri dönerek yerleşiyor; hızlanırken gidiş yönünde uzuyor, dururken basılıyor ve birkaç kez sallanıyor; adaya geri dönen şekil adayı da sallıyor. Cam belirirken solmuyor, bükülmesi büyüyerek beliriyor; giderken bükülmesi azalarak kayboluyor.
- Daha bitmedi: Apple'ın videosuyla kare kare karşılaştırma bekliyor; ona kadar denemen gereken bir şey yok.

Kanıt: birim testleri (kenar squircle; ışık yalnızca kenar boyunca ve içe bükülüyor; indis ve kalınlık arttıkça daha çok; şekil yerine biraz geçip yerleşiyor; uzayıp basılıp en az iki kez sallanıyor; alanı ve ortası korunuyor; geri dönen şekil adayı sallıyor, tek başına ada sallanmıyor); iç içe çalıştırmada önceki cam testleri yeni modelle de geçiyor.

### 7.1d Apple'ın videosuyla eşleştirilmiş cam

Apple'ın WWDC25 "Meet Liquid Glass" videosu (ve iOS 27 Siri videosu) indirildi, sahneler kare kare agentwm'de aynı arka planla yeniden kurulup yan yana karşılaştırıldı:

- Kırılma: ufuk üstündeki haptan ölçülen eğri (kenarda kısa kenarın 0.45'i kadar içeriden, (1 - derinlik/kenar)^1.6, kenar bandı kısa kenarın 0.26'sı).
- Dokununca: cam içten beyaz ışıyor ve hafif şişiyor, şekiller 0.16 sn sonra yola çıkıyor; bölünmede gövde büyük hedefe uzuyor, loblara ayrılıyor, boyunlar incelip bir kez kopuyor (toplam ~0.9 sn, Apple'ınkiyle aynı sürede).
- Menü gibi hızlı açılmalar için ayrı yay ayarı (Apple'da ~0.25 sn).
- Birleşirken gövde bir kez basılıp uzayarak sallanıyor.
- Ekran kenarından damla gibi çıkan koyu küre (iOS 27 Siri): kenara yapışık çıkıyor, boyun kopuyor, yerine sekerek oturuyor; kaldırılınca kenara geri giriyor. Üstü koyu, altı berrak.
- Sınır: iPad'deki Siri çıkışının net bir referansı bulunamadı (Apple'ın videosunda yalnızca iPhone sürümü var); zamanlaması diğer sahnelere göre ayarlandı. Cam içindeki içeriğin bükülmesi ve hareket eden ışık shell ile (7.2) gelecek.

Elle denemen gereken (gerçek ekranda, gözle):
1. `agentwm msg debug-glass demo-select`, sonra `agentwm msg debug-glass demo-split`, sonra yine `demo-select`: düğme ışıyıp üçe bölünmeli, geri birleşirken sallanmalı.
2. `agentwm msg debug-glass demo-siri`, sonra `agentwm msg debug-glass '[]'`: koyu küre üst kenardan damla gibi çıkıp geri girmeli.
3. Yavaş izlemek için komutun sonuna `--slow 4` ekle.

### 7.1e Apple'ın WWDC26 tanıtımı ve tasarım kılavuzuyla eşleştirilmiş cam

WWDC26 Keynote'undaki cam sahneleri (kaydırıcı, toggle, sekme çubuğu) ve Apple'ın tasarım kılavuzundaki (HIG Materials) resmi görseller, aynı arka plan, aynı yer ve aynı boyutla agentwm'de yeniden çizilip yan yana karşılaştırıldı (düzenek `target/glass-bench/`, Apple'ın görselleri repoya girmez):

- Kenar ince: bükülme en kenarda güçlü, kısa kenarın 0.06–0.085'i içeride sönüyor; ortası arkadakini olduğu gibi gösteriyor. WWDC25'teki ufuk hapının geniş kenarı yeni kanıtlarla değişti.
- Dokunulan kontrolün merceği (`lens`): buzsuz, ince kenar, hemen içinde hafif ters bükülme (kenarın ötesindeki zemin içeride sivri uçlu bant olarak görünüyor), altta parlak kenar ışığı.
- Apple'ın türleri: regular (varsayılan), clear (fotoğraf ve video üstü, az boya, az buz), identity (cam yok).
- Gölgeler çok daha hafif; buzlanma camın boyutuyla birlikte büyüyor.
- Cam kapatılabiliyor: config'de `[glass] enabled = false` (cam istekleri reddedilir, adalar kalkar) ve derlemeden çıkarılabiliyor (`glass` özelliği).

Elle denemen gereken (gerçek ekranda, gözle):
1. `agentwm msg debug-glass demo-select`, `demo-split`, yine `demo-select`: düğmeler ince kenarlı, gölgesi hafif olmalı.
2. Bir mercek: `agentwm msg debug-glass '[{"shapes": [[800,400,240,150,75]], "lens": true}]'` (bir pencerenin üstünde), sonra `'[]'`.

### 7.1f Alt-Tab ve bildirimler camda, döndürülmüş ekranlar, imleci izleyen ışık

- Alt-Tab (Apple'ın kuralına göre değişti: cam yalnız küçük kontrollerde, büyük alanlarda bulanık "standart malzeme"): arkadaki ekran geniş bulanıklaşıp kararıyor, önizlemeler doğrudan bunun üstünde; seçili pencere ince bir mercek camın içinde, üstteki kapsam satırı cam bir hapta. Büyük cam tepsi kaldırıldı.
- Bildirimler (ayar hatası, "ayarlar yüklendi", ajanın izin sorusu): renkleri yarı saydam, köşeleri yuvarlak, arkalarında cam var. Renkleri anlamlarını korusun diye yeterince güçlü.
- Cam kapalıyken (`[glass] enabled = false`) Alt-Tab ve bildirimler eski düz hâline döner.
- Döndürülmüş ekranlarda (`transform = "90"` gibi) cam artık çiziliyor; daha önce hiç çizilmiyordu. Aynı düzeltmeyle döndürülmüş ekranda duvar kağıdı, bildirimlerin ortalanması ve ekran görüntüsünün yönü de doğru.
- Adaların parlak alt kenarı imleç yaklaştıkça imlece doğru dönüyor (400 piksel içinde), uzaklaşınca yerine dönüyor. Etki ince, Apple'ın eğince kayan parlaklığına benzer.

Ajan testleri gösterdi: döndürülmüş ekranda camın altındaki renkler doğru yerde, ışığın imlece dönüp geri gelmesi, izin sorusu ve hata bildirimlerinin renkleri, cam açıkken Alt-Tab'ın çalışması.

Elle denemen gereken (gerçek ekranda, gözle):
1. Alt+Tab'ı basılı tutup Tab'la gez: cam tepsi ve mercek hoşuna gidiyor mu, yazılar okunuyor mu.
2. Bir ada açıp (`agentwm msg debug-glass demo-select`) imleci yanında gezdir: parlak kenar imlece dönüyor mu, rahatsız ediyor mu.

### 7.1g macOS Tahoe gibi Alt-Tab ve duvar kağıdı slaytı

- Alt-Tab, macOS Tahoe'nun uygulama değiştiricisi gibi: ekranın ortasında, baştan sona uzanan açık, buzlu bir cam şerit; üstünde her uygulamanın simgesi bir kez (en son kullandığın penceresiyle). Seçili simgenin arkasında yumuşak koyu bir kare. Ekran kararmıyor. Pencere önizlemeleri ve camın kenar bükülmesi kaldırıldı.
- Simgeler uygulamanın masaüstü dosyasından ve simge temasından (`[theme] icon_theme`, yoksa hicolor, Adwaita, breeze) okunuyor; PNG ve SVG. Bulunamayan uygulamaya genel bir simge çıkıyor.
- Aynı uygulamanın pencereleri arasında: Alt basılıyken Tab'ın üstündeki tuş (Türkçe klavyede "). O zaman şeritte o uygulamanın her penceresi var ve altta seçili pencerenin başlığı yazıyor. `w` ve `o` ile çalışma alanı ya da ekranla sınırlayınca altta bunu söyleyen bir satır çıkıyor.
- Duvar kağıdı: `[background] image` bir klasör olabiliyor; resimler karışık sırayla, `interval` saniyede bir (varsayılan 60) yumuşak bir geçişle değişiyor. Config'te `~/Pictures/Wallpapers`, dakikada bir (Plasma'daki gibi).

Ajan testleri gösterdi: her uygulamanın bir kez görünmesi, simgelerin ekrana sığması, simge bulma (masaüstü dosyası, tema, SVG ve PNG), Alt-Tab sırası ve aynı uygulama süzgeci, klasörden duvar kağıtlarının geçişle değişmesi.

Elle denemen gereken (gerçek ekranda, gözle):
1. Alt+Tab'ı basılı tut: şerit ve simgeler Apple'ınkine benziyor mu, simgelerin hepsi doğru mu?
2. Bir dakika bekle: duvar kağıdı yumuşakça değişiyor mu?

### Liquid Glass UI L1–L3 (liquidglass dalı, Config'e geçmedi)

- L1: Adalar (`agentwm msg debug-glass ...`) artık Liquid Glass UI'ın cam motoruyla çiziliyor: arkası açıksa beyaz, koyuysa siyah cam; kenarı çevresini yansıtıyor; yan yana duran camlar 6 piksel yakına gelince birleşiyor.
- L2: Cam imleç üstüne gelince şişiyor, basınca büyüyüp parlıyor, basılı tutup çekince birkaç piksel peşinden geliyor. Tıklama alttaki pencereye gidiyor.
- L3: `agentwm msg debug-controls` ekranın ortasına bir panel üstünde kitin Switch, Checkbox (köşeli ve yuvarlak) ve Slider kontrollerini koyuyor (`--dark` koyu tema, `--off` kaldırır). Fareyle çalışıyorlar; üstlerine yapılan tıklama alttaki pencereye gitmiyor.

Ajan testleri ve karşılaştırmalar gösterdi: Button, Card, Switch, Checkbox ve Slider'ın durağan ve basılı hâlleri sitedekiyle aynı arka planda yan yana neredeyse aynı; şişme, parlama, çekme, Switch'in tıklayınca ve sürükleyince geçmesi, Checkbox'ın işaretlenmesi, Slider'ın sürüklenmesi.

Elle denemen gereken (dal Config'e bağlanınca, gerçek ekranda):
1. `agentwm msg debug-controls` ile kontrolleri açıp fareyle oyna: his ve hız sitedekine benziyor mu?
- L4: Shell için `agentwm-glass-v1` protokolü: bir program kendi yüzeyinin altına cam isteyebiliyor ve her karede camın şeklini gönderiyor. Küçük bir deneme programı (`agentwm-glass-client`) ekranın üstünde cam bir düğme gösteriyor. Bunun elle denenecek bir yanı yok: ajan testi düğmenin çizildiğini, basınca büyüdüğünü, tıklamanın programa ulaştığını, ajanların programlarının protokolü göremediğini ve cam kapatılınca programa "düz çiz" dendiğini gösterdi.
- L5a: Metin için `agentwm-text`: sitenin yazı tipi Geist (yoksa sistemin sans-serif'i), rustybuzz ile şekillendirme, eksik harfler için başka yazı tipine geçme, satır kırma ve çizim. Henüz ekranda kullanan bir yer yok; elle denenecek bir şey yok. Sitedeki Switch etiketiyle aynı genişlikte (77,25 ve 111,5 piksel) ve yan yana neredeyse aynı çiziliyor.
- L5b: `agentwm-shell` adlı shell programının ilk hâli: ekranın üstünde ortada cam bir hapın içinde saat. Cam arkasına göre açık ya da koyu çıkıyor, yazı da ona göre koyu ya da beyaz. Pencereler adanın altından başlıyor. Ajan testi saatin koyu duvar kağıdında koyu camda beyaz yazıyla çizildiğini gösterdi. Config'e geçince elle denenecek: saat doğru mu, ada göze hoş geliyor mu.
- L5c (ilk parça): Kitin Button'ı arayüz kütüphanesinde: clear ve tinted (renkli) cam, dört boy. `agentwm-shell --gallery buttons X,Y` sitedeki örneğin aynısını gösteriyor. Elle denenecek bir şey yok: ajan sitedekiyle yan yana karşılaştırdı.
- L5c (ikinci parça): Button Group ve Badge. `agentwm-shell --gallery group X,Y` ve `--gallery badge X,Y` sitedekilerin aynısını gösteriyor; gruptaki saat ve geri düğmeleri imleç gelince kelimesini açıyor, rozetin yazısı camın altından kayıyor ve imleç üstündeyken hızlanıyor. Elle denenecek bir şey yok: ajan sitedekiyle yan yana karşılaştırdı.

#### Liquid Glass UI'ı gerçek oturumda denemek (Config liquidglass dalında, 18c6a0b)

Oturumu kapatıp yeniden aç. Sonra:
1. Ekranın üstünde, ortada camda saat görünüyor mu (Waybar'ın altında)? Saat doğru mu, imleç üstüne gelince cam şişiyor, basınca parlıyor mu?
2. `agentwm msg debug-controls` (koyu için `--dark`, kaldırmak için `--off`): Switch, Checkbox ve Slider fareyle sitedeki gibi hissettiriyor mu?
3. `agentwm-shell --gallery group 400,300` ve `agentwm-shell --gallery buttons 400,200` (Ctrl+C ile kapanır; ekranı kapladıkları için açıkken tıklamalar onlara gider): düğmeler, imleç gelince kelimesi açılan grup ve camlar göze nasıl geliyor?
4. `agentwm msg debug-glass demo` ile eski adalar artık Liquid Glass UI camıyla çiziliyor; duvar kağıdına göre beyaz ya da siyah cam çıkıyor mu?

Beğenmediğin her şeyi (renk, boyut, hız, his) yazman yeterli.
- Düzeltme (d204c10): Kontroller imleç yaklaşınca titriyordu (gerçek ekran yalnızca değişen yeri yeniden çizdiği için kenarları üst üste biniyordu); shell paketlenmiş hâliyle hiç açılmıyordu. Oturumu yeniden açıp yukarıdaki adımlara dön.
- L5c (son parça): Card'ın içi. `agentwm-shell --gallery cards X,Y` sitedeki hava durumu ve takvim kartlarını gösteriyor. Elle denenecek bir şey yok: ajan sitedekiyle yan yana karşılaştırdı.
- Liquid Glass uyum düzeltmeleri (kit `ce60ac1` ile karşılaştırma sonrası):
  - Compositor cam tuvalini tam piksele yuvarlarken camın merkezini yerinde tutuyor (0,5–1 px zıplama giderildi).
  - Çekme/şişme anında gölgenin büyümemesi için `uRoom` gönderiliyor.
  - Birleşme (`cohere`) yalnızca düğmelere uygulanıyor; Card, Badge ve yüzeyler (`Kind::Surface`) erimiyor, iç içe düğmeler birbirine yapışmıyor.
  - Düğme içeriği (yazı/simge) hover, basma ve çekme hareketiyle birlikte büyüyüp sürükleniyor.
  - Button Group kelime açılış eğrisi kitteki 320 ms `cubic-bezier(0.4, 0, 0.6, 1)` oldu; shell artık adımdan sonra yerleşimi yenileyip aynı karede çiziyor; Card gölgesi satır/sütun tablosuyla hızlandı.
  - Ajan testleri gösterdi: `uRoom` ölçeklenmesi, yüzeylerin ve iç içe düğmelerin erimemesi, tuval yuvarlamasında merkezin sabit kalması, 320 ms açılış eğrisi, çekilen düğmede yazının camla birlikte hareket etmesi ve tüm workspace/headless testleri (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery buttons 400,200`: bir düğmeye basılı tutup sağa/sola çek — içindeki yazı ve simge de camla birlikte sürüklenip büyüyor mu, gölge kenarı sıçramıyor mu?
    2. `agentwm-shell --gallery group 400,300`: saat/geri simgelerinin üstüne gel — kelime açılışı daha yumuşak ve camla tam eşzamanlı mı?
- L5 Grup 2 (Select): Kitin `GlassSelect` ve yapışkan `GlassPopup` bileşeni baştan yazıldı (`agentwm-gfx::liquid::Popup`, `agentwm-compositor`'da `tone_of` ile kontrol tonunu devralma, `agentwm-ui::select` ve `agentwm-shell --gallery select`).
  - Ajan testleri gösterdi: 60/120/144/165 Hz ve 6–7 ms değişken kare adımlarında açılma, boyun kopması, ayrılan listenin `Kind::Surface` olarak kontrol tonunu devralması (`strength = 0`, `cursor_light = false`), kapanışta kayıtlı açılışın tersten temiz oynatılması, hızlı aç-kapada seçeneklerin camdan önce gelmemesi, devre dışı seçeneğe tıklamanın listeyi kapatmaması, release çizim süresinin 2,5 ms altında olması ve tüm workspace/headless testleri (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery select 400,200`: Düğmeye basılı tut (çekme ve şişme) ve üstünde bırak — liste akıcı biçimde şişip koparak açılıyor mu, açıldıktan sonra 1 px kayma ya da ton/bulanıklık değişimi oluyor mu?
    2. Seçenekler arasında gez ve birine tıkla (ve devre dışı "Pickup" seçeneğine tıkla), ayrıca hızlıca arka arkaya aç-kapa yap — yazılar camdan önce geliyor mu, kapanınca altta parça kalıyor mu?
- L5 Grup 2 (Dropdown Menu): Kitin `GlassDropdownMenu` bileşeni (`Actions` tetikleyici + ortalı eylem listesi, Hugeicons `Pencil`, `Copy`, `Share`, `Delete` ve `ChevronDown`, ayırıcı çizgi, kırmızı `Delete`, ortak yapışkan `Popup` motoru) ve `agentwm-shell --gallery menu X,Y` eklendi.
  - Ajan testleri gösterdi: menünün tetikleyici altında ortalanması, ayrılan yüzeyin kontrol tonunu devralması (`tone_of`), ayırıcıya tıklamanın menüyü kapatmaması, `Delete` eyleminin çalışıp menüyü kapatması, tüm ikonların çizilmesi ve tam workspace gate (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (compositor değişmedi, oturumu kapatman gerekmiyor):
    1. `agentwm-shell --gallery menu 400,200`: `Actions` düğmesine tıklayıp aç — menü ortalı şişip kopuyor mu, simgeler, ayırıcı ve kırmızı `Delete` satırı net ve düzgün görünüyor mu?
- L5 Grup 2 (Tabs): Kitin `GlassTabs` ve kayan cam merceği (`GlassLens`) eklendi (`agentwm-gfx::liquid::Tabs`, compositor'da `over` cam ile üst `wl_subsurface` ön katmanı sıralaması, `agentwm-ui::tabs` + `paint_front`, `agentwm-shell` ön katman alt yüzeyi + ilk kare `dt` gecikme düzeltmesi ve `agentwm-shell --gallery tabs X,Y`).
  - Ajan testleri gösterdi: tıklayınca merceğin berraklaşarak kayması, konarken kısa ışık (`GLOW_BRIEF`) yakıp buzlanarak ön katman yazısına geçmesi, basılı tutup sürüklemede imleci izleyip bırakılan sekmeyi seçmesi, başka sekmede 100 ms basılı tutunca camın orada belirip dışarı bırakınca sönmesi ve tam workspace gate (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery tabs 400,200`: Sekmelere tıkla — mercek kayarken geçtiği yazıları büküp konarken kısa parlayarak düz beyaz/koyu hapa oturuyor mu?
    2. Seçili sekmeden tutup sağa sola hızlıca sürükle ve bırak (ayrıca başka bir sekmede 100 ms basılı tutup dışarıda bırak) — sürükleme akıcı ve imleci gecikmeden izliyor mu?
- L5 Grup 2 (Popover ve Menu — Grup 2 tamamlandı): Kitin `GlassPopover` (`opening: 'morph'`, `from: 'bottom'`, `over: 'center'`) ve `GlassMenu` (`opening: 'grow'`) bileşenleri eklendi (`agentwm-gfx::liquid::Opening::{Morph, Grow}` + `ContentView`, `agentwm-ui::{popover, menu}` + `blit_transformed_clipped` + yeni simgeler `AlarmClock`, `Moon`, `Sunrise`, `Heart`, `Download`, ve `agentwm-shell --gallery popover X,Y`, `--gallery grow-menu X,Y`).
  - Ajan testleri gösterdi: `Morph` modunda kontrolün yukarı fırlatılıp 100 ms sonra tek cam olarak popovere dönüşmesi, içeriğin cam şekline göre ölçeklenip yuvarlatılmış kırpmayla oturması, yumuşak kapanış (`closeSoft`, `closeSpeed = 14`), seçenek tıklanınca tetikleyici yazısının güncellenmesi ve release çizim süresinin 3,5 ms altında olması; `Grow` modunda 48×48 yuvarlak düğmenin tek cam olarak menüye doğru fırlayıp şişmesi, içeriğin hafif büyük başlayıp (`contentZoom = 0.22`) yerine oturması, dışarı tıklayınca tek yayla geri toplanması ve tam workspace gate (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (compositor değişmedi, oturumu kapatman gerekmiyor):
    1. `agentwm-shell --gallery popover 500,300`: `Remind me` düğmesine tıkla — düğme önce hafifçe yukarı sıçrayıp ortalanmış karta dönüşüyor mu, içindeki seçeneklerden birine tıklayınca yumuşakça kapanıp düğmenin yazısını güncelliyor mu?
    2. `agentwm-shell --gallery grow-menu 500,200`: Yuvarlak `...` düğmesine tıkla — cam tek parça hâlinde aşağı fırlayıp şişerek menüye dönüşüyor mu, bir eyleme ya da dışarı tıklayınca yuvarlak düğmeye geri toplanıyor mu?
- L5 Grup 3 (Slider, Switch, Checkbox — bileşen hâli): L3'teki GPU kontrol çizicisi artık `agentwm-glass-v1` protokolüne `add_control` isteğiyle bağlandı; `agentwm-ui` içine `Node::Switch`, `Node::Checkbox`, `Node::Slider` ve `Ui::controls()`, `agentwm-shell` içine `--gallery controls X,Y` (buzlu cam kart içinde `Notifications` anahtarı, yuvarlatılmış ve dairesel `Remember me` onay kutuları, `Volume` kaydırıcısı) eklendi.
  - Ajan testleri gösterdi: `ControlSnapshot` JSON gidiş-dönüşü ve birebir çizim eşitliği, `Ui` içinde tıklama/sürükleme ile Switch/Checkbox/Slider değerlerinin güncellenmesi ve anlık görüntü üretimi, `--no-default-features` derlemesi ve tam workspace gate (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (protokol ve compositor değişti, oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery controls 500,300`: Kartın içindeki `Notifications` anahtarını tıkla ve sürükleyip fiske at, `Remember me` kare/yuvarlak onay kutularına tıkla, `Volume` kaydırıcısını sürükle ve çubuğun başka yerine tıkla — hepsi buzlu cam kartın üstünde yerli yerinde, cam mercekleri ve basma ışıklarıyla akıcı çalışıyor mu?
    2. Kartı açık ve koyu duvar kağıdı üzerinde gör: kartın rengiyle birlikte kontrollerin de açık/koyu temaya uyduğunu kontrol et.
- L5 Grup 4 (Input ve Search — damla olarak ayrılan katmanlar): Kitin `GlassInput` (yazı girilince sağ uçtan tek temizle damlası `(×)` ayrılan metin alanı) ve `GlassSearch` (odak/imleç altında 2 sn bekleyince 4 katman damlası zincir hâlinde sağ uçtan ayrılan, yazınca damlaları geri eritip tek cam gövde olarak sonuç listesine büyüyen arama alanı) bileşenleri eklendi (`agentwm-gfx::liquid::Field` + `BUD`/`FIELD_OPTICS`, `agentwm-ui::{Key, input, search}` + 6 yeni simge, `agentwm-shell` içinde `wl_keyboard`/`xkbcommon` Türkçe+ASCII klavye desteği ve `--gallery input`, `--gallery search`).
  - Ajan testleri gösterdi: 144 Hz'de `Input` temizle damlasının köprü kurup kopması ve temizleyince geri erimesi, `Search` 4 katman damlasının sırayla çıkması, yazarken geri eriyip sonuç listesine büyümesi, aksan duyarsız sıralama (`fold_search`), Tab tamamlama, Enter/ok tuşlarıyla seçim ve tam workspace gate (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (compositor değişmedi, oturumu kapatman gerekmiyor):
    1. `agentwm-shell --gallery input 400,250`: Alana tıklayıp birkaç harf yaz — sağ uçtan yuvarlak `(×)` temizle damlası yapışkan köprüyle ayrılıyor mu? `(×)` damlasına tıkla — metin silinip damla geri eriyor mu?
    2. `agentwm-shell --gallery search 400,200`: Arama alanına tıkla ve 2 saniye bekle — sağ uçtan 4 katman damlası (Apps, Files, People, Actions) simgeleriyle zincir hâlinde ayrılıyor mu? Bir damlaya tıklayıp o katmanı süz (Backspace ile kaldır), sonra `"no"` veya `"ram"` yaz — damlalar geri eriyip tek cam gövde aşağı sonuçlara büyüyor, ok tuşları/Tab/Enter ile seçim çalışıyor mu?
- L5 Grup 5 (Dialog, Accordion, Toast): Kitin `GlassDialog` (`DIM = 0.3` karartmalı arka plan, `omega = 16, zeta = 0.6` giriş yayı, satır içi metin alanı ve kapsül düğmeler), `GlassAccordion` (`tiles` varyantı: açılan öğenin 10 px ayrılıp serbest köşelerinin 18 px yuvarlanması, `stiffness = 300, damping = 20` yayı ve dönen ok) ve `GlassToaster` (`rounded-[22px]` yığılan cam bildirimler, 10 px sızma ve %5 ölçek adımı, tıklayınca `Show less`/`Clear` başlığıyla açılma, 5 sn sonra kendiliğinden kapanma) bileşenleri eklendi (`agentwm-gfx::liquid::{Lens::surface_pane, overlay}`, `agentwm-ui::{dialog, accordion, toaster}` + `Icon::Bell`, `agentwm-shell --gallery dialog`, `--gallery accordion`, `--gallery toast`).
  - Ajan testleri gösterdi: 144 Hz'de Dialog açılış taşması ve kapanış, Accordion komşu ayrılması ve serbest köşe yuvarlaması, Toast yığın dizilimi, genişleme ve 5 sn otomatik kapanma, `Ui` tıklama/klavye/mercek testleri ve tam workspace gate (`ALL-CHECKS-PASSED`).
  - Elle denemen gereken (compositor değişmedi, oturumu kapatman gerekmiyor):
    1. `agentwm-shell --gallery dialog 400,250`: `Spring launch` düğmesine tıkla — arka plan kararıp ortada buzlu cam `Rename Board` penceresi yaylanarak açılıyor mu? Yeni ad yazıp (Ctrl+A / Ctrl+Backspace dahil) `Save` ya da `Enter` ile kaydettiğinde tetikleyici düğmenin yazısı güncelleniyor mu, `Cancel` / `Escape` / dışarı tıklama kapatıyor mu?
    2. `agentwm-shell --gallery accordion 400,200`: Sorulara sırayla tıkla — açılan kart komşularından 10 px ayrılıp köşeleri yuvarlanıyor, sağdaki ok yumuşakça dönüyor ve cevap metni netleşerek açılıyor mu?
    3. `agentwm-shell --gallery toast 400,250`: `Notify` düğmesine arka arkaya 3–4 kez tıkla — sağ üstte cam bildirimler üst üste yığılıyor mu? Yığına tıklayıp listeyi genişlet (`Show less` / `Clear`, tek tek `×` veya eylem düğmesiyle kapatma) ve imleci çekince 5 saniye sonra kendiliğinden kapanmalarını gözlemle.
- L5 Grup 6 (`ActionButton` — damla ayrımlı eylem düğmesi): Kitin `GlassActionButton` bileşeni (`bilalgursen/liquid-glass` `ce60ac1` kaynağından birebir) eklendi (`agentwm-gfx::liquid::ActionButton`, `agentwm-ui::action_button` + `Icon::RotateCcw`, `agentwm-compositor` tinted-only yüzeylerde `Tone` bildirimi ve `agentwm-shell --gallery action`).
  - Ajan testleri gösterdi: `ActionButton` yay/damla/köprü (`uDrop`/`uBodyX`/`reach` taşma payı)/`NOD_AT`/merkez flaş/`--glass-bend` birim testleri, durum makinesi (`Idle -> Pending -> Success`, hata toparlanması, `reset_after`, `reset_action`, bayat tamamlama düşürme, `touched` koruyucusu, klavye odağı), canlı başlıksız compositor+GLES render'ında sağ kenar kırpmasız hover şişmesi, basınca eriyen köprü, harf harf bulanıklaşarak daralan metin geçişi, dönen bekletme yayı ve çizilen onay işareti.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery action 400,320`: Üstteki `Deploy to production` düğmesinin üstüne gel, basılı tut ve bırak — sağdaki ok damlası hover'da kırpılmadan gövdeyle şişip basılı tutunca yapışkan köprüyle birleşiyor, bırakınca `Deploying` ve dönen yayla daralıp `Deployed ✓` ile parlayarak oturuyor mu? Altındaki `Start over` düğmesine basınca damla yeniden ayrılıyor mu?
    2. Alttaki `Add to cart` düğmesine bas (2,4 sn sonra kendiliğinden sıfırlanıp `+` damlasını geri ayırıyor mu) ve `Send (fails)` düğmesine bas (`Not sent, retry` hata metnine dönüp tekrar tıklanabiliyor mu)?
- L5 Grup 6 (`SlideToConfirm` — kaydırarak onayla): Kitin `GlassSlideToConfirm` bileşeni (`bilalgursen/liquid-glass` `ce60ac1` kaynağından birebir) eklendi (`agentwm-gfx::liquid::SlideToConfirm` + `Lens::fixed_color`, `agentwm-ui::slide_to_confirm`, `agentwm-compositor` `fixed_color` ton/probe düzeltmesi ve `agentwm-shell --gallery slide`).
  - Ajan testleri gösterdi: tutamak isabet testi, erken bırakmada yayla dönüş, fiske atma (`way >= 0.5`, `>= 600 px/s`), tam sürüklemede anında onay, zar şişmesi ve sıkışan Bezier köprü, açılış/iniş ezilmesi, `4,2 sn` dürtme, klavye adım/`Space`+`Enter` basılı tutma ve odak çıkışı iptali, 4 boyut yerleşimi, canlı başlıksız compositor+GLES render'ında `Snooze` turuncu üst yansıması, mavi dolgu + senkron `"Send"` kopyası, `"Sending"` dönen yayı, `"Sent"` parıltısı ve koyu/açık ton uyumu.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery slide 200,120`: Üstteki alarm demosunda (`Slide to stop`) tutamağı yarıya kadar sürükleyip bırak — cam tutamak alttaki yazıyı büküp zar gibi şişiriyor, üst kenarında turuncu `Snooze` yansımasını alıyor ve bırakınca geri zıplıyor mu? Sona kadar çek — sağda `Stopped` diye toplanıp 2,6 sn sonra kendiliğinden başa dönüyor mu?
    2. Alttaki `Send` kaydırıcısını çek — arkasından mavi dolgu boğumlu köprüyle gelip içindeki beyaz `Send` yazısını hizalı tutuyor, bırakınca `Sending` dönen yayıyla daralıp `Sent` parıltısıyla oturuyor ve 2,6 sn sonra başa dönüyor mu? (İstersen Tab ile seçip `Space`/`Enter`'a basılı tutarak da kaydırabilirsin.)
- L5 Grup 6 (`DateReel` — silindirik tarih/saat makarası): Kitin `GlassDateReel` bileşeni (`bilalgursen/liquid-glass` `ce60ac1` kaynağından birebir) eklendi (`agentwm-text` `tnum` OpenType özelliği, `agentwm-gfx::liquid::DateReel`, `agentwm-ui::date_reel` + fare tekerleği/`Shift+Tab`, ve `agentwm-shell --gallery date-reel`).
  - Ajan testleri gösterdi: artık yıl ve ay->gün sıkıştırması, 12/24 saat dönüşümü, `rubber_band` aşırı çekme direnci, tıklama/sürükleme/fiske süzülmesi, `WHEEL_SPRING` tekerlek durgunluk kenetlenmesi, giriş sırasıyla (`stagger`) dönme, dışarıdan en kısa döngüsel dönüş, `min`/`max`/`unavailable` geçersizlik rengi, klavye gezinimi ve `#3291FF` odak halkası, canlı başlıksız compositor+GLES render'ında koyu/açık ton uyumu, 3 preset cam düğmesi (`In an hour`, `Tomorrow, 9:00`, `Monday, 9:00`) ve canlı özet satırı.
  - Elle denemen gereken (compositor değişmedi, `just switch` sonrası yeni oturum açman gerekmiyor):
    1. `agentwm-shell --gallery date-reel 300,80`: Açılışta makara sütunları sırayla dönüp netleşiyor mu, ortadaki seçim bandı düz dolgu olarak keskin yazıyı arkadaki soluk silindirden ayırıyor mu?
    2. Herhangi bir sütunu yukarı/aşağı sürükle, fare tekerleğiyle çevir, merkez dışındaki bir satıra tıkla ve `AM/PM` ya da yıl sütununu sınırından öteye çek — akıcı dönüp oturuyor, `AM/PM` sınırda lastik gibi esneyip geri dönüyor ve alttaki tarih özeti durunca güncelleniyor mu?
    3. Alttaki `In an hour`, `Tomorrow, 9:00` ve `Monday, 9:00` cam düğmelerine sırayla bas — sütunlar basamaklı dönerek hedefe oturup özet yazısını güncelliyor mu? (`Tab` + ok tuşlarıyla da gezebilirsin.)
- L5 Grup 7 (`Sweep` — sayfa geçişindeki renk dalgası): Kitin `sweepPage`'i ve dalgası (`bilalgursen/liquid-glass` `ce60ac1`, Distortion Waves) birebir taşındı (`agentwm-gfx::liquid::{wave, sweep}`, `agentwm-glass-v1` `set_sweep`, compositor'da ekranın üstüne çizen dalga, `agentwm-ui::sweep_demo` ve `agentwm-shell --gallery sweep`).
  - Ajan testleri gösterdi: kitin kendi dalga dosyaları tarayıcıda, başlıksız agentwm'in aldığı aynı eski/yeni sayfa resimleriyle aynı anlarda (0,1 sn adımla dalganın sonuna kadar) çizdirildi; Top, Bottom, Left, Right ve Button yönlerinin hepsinde fark piksel başına 1/255'in altında (`target/karsilastirma/sweep/side/`). 144 Hz, 60 Hz ve 6–7 ms değişken adımlarda dalga aynı anda aynı yerde.
  - Elle denemen gereken (compositor ve protokol değişti, oturumu yeniden açtıktan sonra):
    1. `agentwm-shell --gallery sweep 500,150`: Yön sekmelerinden birini ve bir renk setini seç, `Play`'e bas. Dalga gerçek 144 Hz ekranda takılmadan ekranı geçiyor, arkasında `Page two` görünüyor mu? `Button` yönünde halka düğmenin altından açılıyor mu?
    2. Bir kez açık, bir kez koyu duvar kâğıdında dene: açık sayfada dalga daha soluk ve koyu kenar çizgili, koyu sayfada parlak beyaz çekirdekli mi?
- Cam görünümü: rust-glass malzemesi (`MasterKPG/rust-glass` `92ca11a`). Kitin bileşenleri ve hareketleri aynı; yalnızca camın malzemesi (kırılma, yüz, kenar ışığı, koyu kenar çizgisi) değişti. Karşılaştırma görüntüleri: `target/karsilastirma/glass-look/`.
  - Ajan gösterdi: başsız render'da önce/sonra/rust-glass yan yana, kenar yakın çekimlerinde parlak çizgiyle dış çizgi arasındaki şerit yok; basma, sürükleme ve damla hâlleri çiziliyor; tüm testler geçti.
  - Elle denemen gereken:
    1. Gerçek ekranda `agentwm-shell --gallery buttons 200,150` ve `--gallery controls 400,200` aç: kenar ışığı tam kenarda mı, arada ince şerit kalmadı mı, cam rust-glass'ın önizlemelerine (`preview/buttons.jpg`) benziyor mu?
    2. Açık ve koyu duvar kağıdında bir düğmeye bas, Switch'i çek: cam doğal görünüyor mu, bir yerde fazla parlak ya da fazla koyu kalıyor mu?
- L5 Sayaç (`GlassCounter` — tamburda dönen rakamlar): Kitin `glass-counter.tsx`'i (`bilalgursen/liquid-glass` `ce60ac1`) birebir taşındı (`agentwm-gfx::liquid::counter`, `agentwm-ui::counter`, `agentwm-shell --gallery counter`). Bununla L5 bitti.
  - Ajan testleri gösterdi: kitin kendi fonksiyonlarıyla 144 Hz'de hücre hücre aynı değerler; 60 Hz, 144 Hz ve 6–7 ms değişken adımlarda aynı iniş; dönerken değer değişince tamburun kaldığı yerden sürmesi. Sitedeki demo başsız Chromium'da adım adım saatle, bizimki başsız agentwm'de aynı karelerde çekildi (Week'ten Year'a ve Day'e; `target/karsilastirma/counter/side/` ve `day/side/`): basamaklar aynı karede aynı yerde, aynı bulanıklıkta; fark yalnızca harf kenarlarında. Shell'in içerik çizimi dönüş boyunca kare başına en çok yaklaşık 2,9 ms (sayacın kendi payı 1 ms'nin altında).
  - Elle denemen gereken (compositor değişmedi, oturumu kapatman gerekmiyor):
    1. `agentwm-shell --gallery counter 500,200`: Sekmeler arasında tıkla (Day, Week, Month, Year). Gerçek 144 Hz ekranda rakamlar takılmadan dönüp küçük bir yaylanmayla yerine oturuyor mu, değişmeyen basamak yerinde kalıyor mu? Dönüş bitmeden başka sekmeye geçince tamburlar sıçramadan yeni rakama sürüyor mu?
- L6a (compositor'ın kendi arayüzü, Alt-Tab): Compositor artık kendi arayüzünü shell'le aynı kütüphaneyle çiziyor (`agentwm-ui` içeriği işlemcide boyuyor, camı doğrudan kendi cam çizicisine veriyor). Alt-Tab bununla yeniden yapıldı: şerit kitin Popover camı, seçim Tabs'in kayan merceği, açılış ve kapanış kitin Dialog hareketi. Davranış (sıra, tuşlar, fare) aynı.
  - Ajan testleri gösterdi: açılış (0,92'den büyüyüp belirme), 0,15 sn'lik kapanış, seçimin mercek olarak kayıp düz vurguya dönmesi, animasyonlar kapalıyken her şeyin hemen sonunda olması, yazının camın açık/koyu çıkmasına göre renk değiştirmesi; başsız agentwm'de açık ve koyu pencereler üstünde açılma, seçimin bir sonraki simgeye geçmesi, `w` ile alttaki yazı ve Esc ile kapanma (`target/karsilastirma/l6/alttab/`). Eski Alt-Tab testleri de geçiyor. Bir karenin işlemci payı ortalama 0,005 ms; yazı değişip yeniden boyandığı karelerde en çok yaklaşık 0,5 ms; durgunken hiç boyama yok.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. Birkaç pencere açıp Alt'ı basılı tutarak Tab'a bas: şerit küçükten büyüyerek yumuşakça geliyor mu? Tab'a basmaya devam et: seçim gerçek 144 Hz ekranda cam mercek olarak simgeden simgeye kayıp yerine oturuyor mu? Alt'ı bırakınca şerit kısa bir solmayla gidiyor mu?
    2. Açık ve koyu duvar kâğıdında (ya da açık ve koyu pencerelerin üstünde) Alt+Tab'a basılıyken `w`'ye bas: alttaki yazı ve camı okunaklı mı, şerit göze hoş görünüyor mu?
- L6a düzeltme (Alt-Tab paneli): Şerit kalktı; simgeler ekranın tam ortasında, köşeleri yuvarlak, genişliği uygulama sayısına göre değişen bir panelde. Cam renksiz (berrak), koyu sayfada kararmıyor. Seçim artık büyümüyor, yalnızca kayıyor. Açılış ve kapanış hareketi aynı kaldı.
  - Ajan testleri gösterdi: panelin genişliği uygulama sayısından geliyor ve tam ortada duruyor, çok uygulamada ekrana sığıyor; camda buzlanma/bulanıklık yok; seçim kayarken boyu, köşesi ve saydamlığı hiç değişmiyor, panel kıpırdamıyor, bir saniyeden kısa sürede oturuyor. Başsız agentwm'de açık ve koyu pencereler üstünde 2 ve 5 pencereyle açılış, kayma, `w` yazısı ve kapanış (`target/karsilastirma/l6/alttab2/`).
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. Birkaç pencereyle Alt+Tab: panel ortada ve doğru büyüklükte mi, cam açık ve koyu zeminde göze hoş mu? Tab'a basmaya devam et: seçim büyümeden yumuşakça kayıyor mu? Açılıştaki küçükten büyüme hareketi kalsın mı?
- L6a düzeltme 2 (Alt-Tab: düz panel, cam seçici): Panel artık cam değil; kitin düz popover yüzeyi (açıkta #fbfbfc, koyuda #08090a, ince kenar çizgisi ve kitin popover gölgesi). Açık mı koyu mu olacağı panelin arkasındakine göre seçiliyor. Alttaki yazı hapı da aynı düz yüzey. Seçici (seçili simgenin arkasındaki vurgu) artık berrak bir cam mercek: simgenin üstünde durup onu kenarlarında büküyor; yalnızca yeri kayıyor, boyu, köşesi ve camı hiç değişmiyor. Açılış/kapanış aynı. Cam kapalıyken seçici eskisi gibi düz kare.
  - Kenarlardaki bozulma: hata bulunmadı. Eski paneldeki kancalar kitin yüzey camının "radyal bükme"siydi (kitin `engine.ts` formülüyle birebir aynı: kenardaki ince bir şeritte her nokta panelin ortasına doğru çekiliyor, bu yüzden kenarı kesen çizgi yana kanca yapıyor). Panel artık cam olmadığı için Alt-Tab'da kalmadı. Ölçek 1 ve 2'de kenar bükmesi aynı (yeni test), köşelerde ve düz kenarlarda dikiş ya da kopya kayması yok. Kırpıntılar `target/karsilastirma/l6/rim/`.
  - Ajan testleri gösterdi: panel cam değil ve tam kitin rengi, gölgesi altta; seçici buzsuz cam, kayarken yalnızca soldan uzaklığı değişiyor; başsız agentwm'de açık ve koyu pencerelerde 2 ve 5 pencereyle açılış, kayma, `w` yazısı ve kapanış (`target/karsilastirma/l6/alttab3/`); eski Alt-Tab sıra testi ve Türkçe klavye testi geçiyor.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. Açık ve koyu zeminde Alt+Tab: düz panel ve cam seçici göze hoş mu, seçicinin simgeyi bükmesi fazla ya da az mı?
- L6a düzeltme 3 (Alt-Tab: buzlu panel, ışınlanmayan seçici, yumuşak geliş/gidiş): Panel artık simsiyah ya da bembeyaz değil: arkasını güçlü bulanıklaştıran buzlu bir yüzey. Üstündeki renk (açıkta açık gri, koyuda koyu gri) %80 kapatıyor, arkadaki renkler biraz geçiyor; bükme yok. Yazı hapı da aynı. Cam kapalıyken panel eskisi gibi düz. Seçicinin ışınlanması düzeltildi: switcher dururken kare çizilmiyor, bir sonraki Tab'da aradaki bütün bekleme süresi tek kareye sayılıyor ve yay bir karede hedefe atlıyordu. Artık durduktan sonraki ilk kare sıfırdan başlıyor, bir kare en çok 1/30 sn ilerletiyor; açıkken liste yeniden yapılsa da seçici olduğu yerden kayıyor. Sondan başa dönüş de kayıyor. Geliş 0,96'dan yaysız (zıplamasız) büyüme ve 0,25 sn belirme; gidiş 0,22 sn'de 0,96'ya küçülüp yumuşakça solma.
  - Ajan testleri gösterdi: uzun bir duraklamadan sonra, sondan başa dönerken ve liste değişirken seçici hiçbir karede yolun %20'sinden fazla atlamıyor (düzeltmeden önce bu testler kalıyordu); geliş/gidiş süreleri ve ölçekleri, taşma yok; panel bükmesiz bulanık cam ve %80 renk; başsız agentwm'de renkli pencereler üstünde panelin ardındaki keskin kenar bulanık çıkıyor; koyu zeminde panel koyu gri. Görüntüler `target/karsilastirma/l6/alttab5/` (açık, koyu, renkli; açılış, kayma ve sondan başa kayma kareleri, yazı, kapanış). Eski Alt-Tab testleri geçiyor.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. 144 Hz ekranda birkaç pencereyle Alt+Tab, Tab'a ara vererek ve hızlı basarak: seçici hiç ışınlanmadan kayıyor mu? Panelin buzluluğu, geliş ve gidiş hızı göze hoş mu?
- L6a düzeltme 4 (Alt-Tab: Windows 11 akriliği, takılmayan açılış, izsiz kapanış): Panel artık Windows 11'in açılır menülerindeki "Acrylic" malzemesi, değerleri Microsoft'un açık kaynak WinUI kodundan (`AcrylicBackgroundFillColorDefaultBrush`): arkası 30 px bulanıklaşıyor, renkler tonuyla geçiyor ama parlaklığı malzemeninki (açıkta neredeyse beyaz, koyuda #2C2C2C), üstünde %2 kumlanma. Kenarda Windows'un ince çizgisi, altında gölge. Yazı hapı da aynı. Cam kapalıyken Windows'un yedek rengi (açıkta #F9F9F9, koyuda #2C2C2C), düz.
  - Açılışın takılma sebebi: panelin açık/koyu tonu açılırken yavaşça değişiyordu ve her karede panel işlemcide baştan boyanıyordu; bir kare ~11 ms sürüyordu (144 Hz'de bir kareye 6,9 ms var), bu yüzden kareler atlanıyor, hareket 72 Hz gibi ilerliyordu. Artık panelin açık ve koyu resmi Alt+Tab'a basılınca bir kez boyanıp saklanıyor, ton değişimi GPU'da; hareket her karede tam bir ekran yenilemesi kadar ilerliyor. Başsız 144 Hz ölçüm (debug derleme): önce kare 11–14 ms, her karede yeniden boyama, iki karede bir ilerleme; şimdi kare ortalama 2–3,5 ms, en çok ~6,5 ms, her yenilemede yeni kare ve eşit adım.
  - Kapanıştaki açık renkli izin sebebi: panelin arkasındaki bulanık cam (ve seçici cam) solarken saydamlaşmıyor, yalnızca bulanıklığı azalıyordu; panel kaybolduktan sonra da arkadaki sayfanın biraz açılmış bir kopyası kapanış bitene kadar duruyordu. Artık akrilik ve seçici cam panelle birlikte gerçekten soluyor.
  - Ajan testleri gösterdi: koyu, açık ve renkli zeminde 144 Hz'de açılırken her yenilemede yeni ve eşit ilerlemiş kare var, açılırken panel yeniden boyanmıyor (düzeltmeden önce bu test kalıyordu); açılış ve kapanışın her karesinde panelin dışı zeminle birebir aynı, içi de ancak saydamlığı kadar değişiyor (eski hâlde kapanışta kalıyordu); akrilik değerleri Microsoft'unkilerle aynı. Görüntüler ve iki karede bir alınmış kare dizileri `target/karsilastirma/l6/alttab6/` (`*-open.png`, `*-opening-every-2nd-frame.png`, `*-closing-every-2nd-frame.png`). Eski Alt-Tab testleri geçiyor.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. 144 Hz ekranda birkaç kez Alt+Tab: açılış akıcı mı, kapanışta iz kalıyor mu? Panelin geçirgenliği Windows'taki gibi mi?
- L6 tema: camın rengi (tint). Camın ana rengi artık temadan geliyor, üstüne macOS'teki "duvar kâğıdı tinti" gibi arkadaki ortalama renge doğru çok hafif, yavaş bir kayma var. Config'te `[theme]` altında: `glass_tint = "accent"` (temanın accent rengi; ya da `"#rrggbb"`, ya da `blue`, `purple`, `pink`, `red`, `orange`, `yellow`, `green`, `graphite`), `glass_tint_amount = 0.08` (ana rengin gücü), `background_tint = 0.05` (arkadakinin izi; 0 kapatır). Berrak cam (Alt-Tab seçicisi) ikisini de almıyor; kendi rengi olan düğmeler renklerini koruyor. Araştırma ve kaynaklar `docs/LIQUIDGLASS.md` bölüm 8'de.
  - Ajan testleri gösterdi: düğme galerisi ve Alt-Tab kırmızı, mavi, yeşil ve gri zeminde; arkadakinin izi her pikselde en çok 5–6 seviye ve doğru yöne, gri zeminde yok; mavi ve pembe tema rengi açıkça farklı; config kaydedilince renk canlı değişiyor. Görüntüler `target/karsilastirma/l6/tint/`.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. Config'e `[theme]` altında `glass_tint = "pink"` (ya da sevdiğin bir renk) yaz ve kaydet: Alt-Tab paneli ve shell'in buzlu camları o renge hafifçe dönüyor mu, miktar hoş mu (değilse `glass_tint_amount`'u değiştir)?
    2. Alt-Tab'ı farklı renkte pencerelerin üstünde aç: renk farkı neredeyse fark edilmeyecek kadar mı? Daha az ya da çok istersen `background_tint`'i değiştir (0 kapatır).
- L6a düzeltme 5 (Alt-Tab: buğulu liquid glass panel): Windows akriliği kalktı. Panel ve yazı hapı artık kitin buzlu camı: arkası yumuşakça bulanık ve buğulu görünüyor, temanın tintini alıyor; açıkta açık gri, koyuda koyu gri (simsiyah ya da bembeyaz değil). Kenar bükmesi yalnızca bu panelde yumuşatıldı, kenarda kanca ya da diken yok. Seçici aynı berrak cam, yalnızca kayıyor; açılış, kapanış ve hız aynı. Cam kapalıyken panel buzlu camın ortalama renginde düz.
  - Ajan testleri gösterdi: ince siyah ve beyaz çizgili zeminde panelin kenarının altındaki çizgiler en çok ~3 px kayıyor, kanca yok; panelin içi bulanık; açık, koyu ve renkli zeminde 2 ve 5 uygulamayla görüntüler ve 4× kenar kırpıntıları; 144 Hz'de açılırken her yenilemede yeni kare, yeniden boyama yok; açılışta ve kapanışta iz yok. Görüntüler `target/karsilastirma/l6/alttab7/`. Eski Alt-Tab testleri geçiyor.
  - Elle denemen gereken (compositor değişti, oturumu yeniden açtıktan sonra):
    1. Kendi duvar kâğıdın ve pencerelerinin üstünde Alt+Tab: panelin buğusu hoş mu (fazla ya da az buzlu mu), seçici cam onun üstünde göze hoş mu?
- L6a düzeltme 6 (Alt-Tab: açık zeminde bembeyaz değil, daha az bulanık): açık zeminde panel artık sayfadan biraz koyu, açık gri buzlu cam; arkası hafifçe görünüyor. Bulanıklık yaklaşık yarıya indi, arkadaki şekiller yumuşakça seçiliyor. Koyu zemin, kenar, seçici, açılış/kapanış aynı.
  - Ajan testleri gösterdi: beyaz, açık gri, pastel ve yazılı açık zeminde panel hiçbir yerde beyaza kırpılmıyor, sayfadan biraz koyu ve arkası izleniyor; koyu ve renkli zeminde görüntüler; eski Alt-Tab testleri geçiyor. Önce/sonra görüntüleri `target/karsilastirma/l6/alttab8/compare-*.png`.
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Açık bir pencere ya da açık duvar kâğıdı üstünde Alt+Tab: panel cam gibi mi duruyor (bembeyaz kart değil), bulanıklık şimdi uygun mu?
- L6a düzeltme 7 (Alt-Tab: açıkken renk değiştirmiyor): açık zeminde panel önce griye, sonra beyaza dönüyordu. Sebep: panel, bir önceki açılışta altında okuduğu tonla (ör. koyu pencereler) açılıyor, yeni zemini okuyunca yaklaşık bir saniyede açık görünümüne kayıyordu. Artık her açılış eski okumayı unutuyor ve altındaki zeminin ilk okumasını hemen alıyor; açık kaldıkça renk sabit.
  - Ajan testleri gösterdi: önce koyu (koyu zeminde açık) pencerelerin üstünde açılıp kapandıktan sonra beyaz, açık gri, pastel, yazılı açık ve koyu zeminde 300 ms ile 2 sn arasında panel parlaklığı en çok ~1 seviye değişiyor (önce 126'dan 225'e çıkıyordu), hiçbir yerde beyaza ulaşmıyor. Görüntüler `target/karsilastirma/l6/alttab9/` (önce: `before-*`).
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Koyu bir pencerede Alt+Tab'ı açıp kapat, sonra açık bir pencereye geçip Alt+Tab'ı birkaç saniye açık tut: panelin rengi değişmemeli.
- L6a düzeltme 8 (Alt-Tab: macOS gibi görünüme göre cam): panel artık altındaki sayfaya göre açık/koyu seçmiyor. Config'teki `[theme] appearance` belirliyor: `"dark"` (varsayılan) koyu gri cam, parlak zeminde biraz açılıyor; `"light"` açık cam, koyu zeminde biraz koyulaşıyor. Seçici ve yazı hapı da aynı görünümü izliyor. Tarif macOS'in bulanık + doygun arka, lighten/darken tint katmanı ve yarı saydam dolgusundan (`docs/LIQUIDGLASS.md` bölüm 9).
  - Ajan testleri gösterdi: iki görünümde beyaz, açık gri, koyu gri, siyah ve renkli zeminde koyu cam hep koyu (35–116/255), açık cam hep açık (173–245), koyu cam beyazda siyahtakinden açık, açık cam siyahta beyazdakinden koyu; açık kaldıkça renk değişmiyor; açık cam hiçbir yerde beyaza ulaşmıyor. Görüntüler `target/karsilastirma/l6/alttab10/grid.png` (üst sıra koyu, alt sıra açık).
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Config'te `[theme]` altına `appearance = "light"` yaz, kaydet, Alt+Tab'ı açık ve koyu pencerelerin üstünde aç: macOS'in açık temasındaki gibi mi? Sonra `appearance = "dark"` ile aynısını dene.
- L6 tema (tek tema sistemi): artık her şey tek ayardan: `[theme] appearance = "dark"` ya da `"light"` (yazmazsan koyu). agentwm'in kendi arayüzü (Alt-Tab), shell (saat adası, bütün bileşenler) ve programlara söylenen açık/koyu (GTK, tarayıcılar) hep bunu izliyor. Hiçbir şey arkasındaki sayfaya göre açık ya da koyu olmuyor; arkadaki yalnızca camı çok az oynatıyor. Eski `color_scheme` bir süre daha çalışıyor, uyarı veriyor. Senin config'inde `[theme]` yok, değiştirmen gereken bir şey yok.
  - Ajan testleri gösterdi: tema birim testleri; shell bağlanınca ve config her kaydedilişte temayı alıyor; her galeri sayfası, saat adası ve Alt-Tab iki görünümde beyaz, açık gri, koyu gri, siyah ve renkli zeminde görünümün tonunda kalıyor (koyu görünüm her zeminde açıktan koyu); sayfa koyulaşınca açık camlar dönmüyor. Izgaralar `target/karsilastirma/l6/theme/` (üst sıra koyu, alt sıra açık), önceki derleme `before/`.
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Config'te `[theme]` altına `appearance = "light"` yaz ve kaydet: shell ve Alt-Tab, açık ve koyu pencerelerin üstünde açık mı kalıyor, göze hoş mu? Sonra `"dark"` ile aynısına bak.
- L6 tema düzeltmesi (sayfa üstündeki yazı ve berrak cam): doğrudan sayfaya çizilen yazı (kaydırma sayfasındaki saat, "Time to wake up", sayaç, seçim kutusunun başlığı gibi) ve çok berrak camın (buzlanma 0 ve 0,25 düğmeler, kaydırma düğmesinin yolu) üstündeki yazı artık rengini altındaki sayfadan alıyor: beyaz sayfada koyu, siyah sayfada açık. Buzlu camlar (paneller, kartlar, menüler, Alt-Tab, popup'lar) eskisi gibi temadan.
  - Ajan testleri gösterdi: kuralın birim ve özellik testleri; başsız testte koyu görünümde beyaz sayfada saat koyu, açık görünümde siyah sayfada açık; 0 düğmesinin yazısı da sayfayı izliyor; buzlu camlar görünümün tonunda kalıyor (önceki testler geçiyor). Izgaralar `target/karsilastirma/l6/theme/`, önceki derleme `before2/`.
  - Elle denemen gereken: koyu temada beyaz bir pencerenin üstünde ve açık temada siyah bir pencerenin üstünde gündelik kullanımda okunmayan bir yazı görürsen söyle.
- L6b (bildirimler, izin sorusu, paylaşım etiketi kitin bileşenleriyle): bildirimler kitin Toast'u (buzlu cam, solda kırmızı "!" ya da yeşil "i" simgesi, başlık, gövde, × düğmesi; kitin geliş/gidiş hareketi, ekranın üst ortasında). İzin sorusu kitin Dialog'u (ekranın ortasında, arkası hafifçe karartılıyor; başlık, gerekçe, "2 10 dakika · 3 bu oturumda · 4 her zaman" satırı, "Esc hayır" ve mavi "1 bir kez" düğmeleri). Ajanın sana devrettiği adım aynı Dialog, ama üst ortada ve karartmasız (pencerelerin görünsün diye). Paylaşım etiketi sağ üstte buzlu hap içinde kırmızı rozet. Tuşlar, yazılar, süreler aynı; düğmeler yalnızca tuşları gösteriyor, tıklanmıyor (eskisi gibi).
  - Ajan testleri gösterdi: üçü de iki görünümde beyaz/siyah zeminde görünümün tonunda; açılıp kapanınca iz bırakmıyor; açılırken her yenilemede bir adım ilerliyor, durgunken yeniden boyanmıyor; ajanın klavyesi, faresi ve MCP click/key/type_text/wm_action soruyu cevaplayamıyor ve paylaşımı durduramıyor. Izgaralar `target/karsilastirma/l6/l6b/` (notification, prompt, share-tag), açılış/kapanış kareleri `l6b/frames/`.
  - Elle denemen gereken (oturumu yeniden açtıktan sonra): config'i bir kez bozup düzelt (kırmızı ve yeşil bildirim), bir ajandan masaüstü izni iste ve ekran paylaş: üçü göze hoş ve okunur mu?
- L6 cam maliyeti (görünüm değişmedi): compositor'ın kendi camları (bildirim, izin sorusu, paylaşım etiketi, Alt-Tab) ve shell'in camı artık altlarında bir şey değişmedikçe arkalarını yeniden kopyalamıyor, bulanıklaştırmıyor ve okumuyor. Önceden ekranda bir cam parçası varken başka bir yerde kıpırdayan her şey (video, kayan terminal, pencere animasyonu) her karede bütün camların altını yeniden işletiyordu. Altının rengini okuma da artık en çok 100 ms'de bir ve yalnızca altı değişince. Ekran paylaşılırken programlara giden her kare de camı baştan kopyalatmıyor.
  - Ajan testleri gösterdi: başsız testte durgun bir camdan uzakta bir pencere saniyede 144 kare animasyon yaparken cam bir kez bile kopyalanmıyor ve okunmuyor (önce her kare); altında animasyon varken kopyalanıyor ama saniyede en çok ~10 okuma. Kare süreleri `docs/LIQUIDGLASS.md` bölüm 10'da (ör. camdan uzakta animasyon: 1,24 → 0,80 ms; durgun soru: 3,62 → 1,98 ms). Eski cam, görünüm ve hız testleri geçiyor. Tema ve L6b ızgaraları önceki derlemeyle karşılaştırıldı: ilk hâlde açık görünümde beyaz zemindeki kartlar griye kaçıyordu; düzeltildi (`glass_reads_the_page_it_opens_over`). Düzeltmeden sonra 88 tema karesinin 80'inde ortalama fark 0,01 ve altı (en çok 1–3, kenar yumuşatma); `badge` en çok ~220 ama ortalama ≤0,06 (canlı nokta); `slide` (saat ve kayan yazı parıltısı, ortalama 1,6–2,3) ve `island` (saat, ~0,4–0,5) yalnızca canlı içerikte farklı. L6b'de izin sorusu ve paylaşım etiketi piksel piksel aynı, bildirimde yalnızca metindeki süreç numarası farklı.
  - Elle denemen gereken: yok; gündelik kullanımda bir cam parçası ekrandayken takılma görürsen söyle.
- L6c (Dynamic Island): bildirimler, izin sorusu, devredilen adım, paylaşım etiketi ve shell'in ortadaki saati tek bir adada: ekranın üst ortasında buzlu cam bir hap. Durgunken odaktaki pencerenin başlığı (uzunsa "…" ile kesik). Not gelince büyüyüp birkaç saniye sonra küçülüyor. Hata gelince büyüyüp kalıyor; Esc ya da × kapatıyor, "!" adanın solundan kırmızı cam bir damla olarak ayrılıyor; ona tıklayınca hata geri açılıyor; config düzelince "!" kayboluyor. İzin sorusu adayı aşağı doğru bir listeye büyütüyor: Hayır, Bir kez, 10 dakika, Bu oturumda, Her zaman (vurgu Bir kez'de). Tıklama, rakam, Yukarı/Aşağı + Enter ya da Esc ile cevaplanıyor. Ekran paylaşılırken ada kırmızı nokta ve paylaşan programla genişliyor; başka bir şey gelince nokta sağda küçük bir damlaya ayrılıyor. Karartma yok.
  - Ajan testleri gösterdi: başlık kesme; notun büyüyüp kendiliğinden küçülmesi; hatanın kalması, Esc ve × ile kapanıp "!"e ayrılması, "!"e tıklayınca açılması, düzelince "!"in gitmesi; sorunun tıklama, rakam, ok + Enter ve Esc ile cevaplanması, vurgunun Bir kez'de başlaması; paylaşım damlasının ayrılıp geri erimesi; programlara giden görüntüde adanın olmaması; ajanın klavyesi, faresi ve MCP araçlarının soruyu cevaplayamaması, vurguyu oynatamaması, hatayı kapatıp açamaması, paylaşımı durduramaması; 144 Hz'de her yenilemede bir adım, hareket sırasında ve durgunken yeniden boyama yok. Izgaralar `target/karsilastirma/l6/island/`, kare dizileri `island/frames/`.
  - Sonradan düzeltilenler: (1) Uzakta bir pencere animasyon yaparken durgun adanın camı saniyede ~10 kez kopyalanıyordu; sebep, her okumadan sonra camın renginin float'ın son birkaç bitinde değişmesi ve bunun "değişti" sayılmasıydı. Artık 0 kopya, 0 okuma. (2) İçerik artık camın dışına taşmıyor: büyürken listenin son satırı, küçülürken solan hata yazısı camın kenarında kesiliyor. (3) "!" ayrılırken boyun artık ~0,15 sn görünüyor (kitin "bud" yayı). (4) Paylaşan programın adı 15 harfte kesilmiyor ("agentwm-test-cl" yerine "agentwm-test-client"); sığmazsa ada "…" ile kısaltıyor.
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Bir ajandan masaüstü izni iste: liste göze hoş mu, fareyle ve oklarla seçmek rahat mı?
    2. Bir programla ekranı paylaş, bu sırada izin iste: kırmızı noktanın sağa ayrılıp geri erimesi nasıl görünüyor?
    3. Gündelik kullanımda adanın başlığına ve büyüyüp küçülmesine bak.
- L6d (kütüphanede Island bileşeni, galeride): adanın yeni hâli önce kütüphaneye eklendi; compositor'daki ada henüz değişmedi. Galeride deneyebilirsin.
  - Ajan testleri gösterdi: durgun ada kitin düğmesi (üzerine gelince şişiyor, kenar ışığı imleci izliyor, basınca parlıyor, tıklama geliyor); mesaja büyüyüp × ile küçülüyor; listede satır üzerine gelince vurgulanıyor, tıklama, oklar + Enter, rakam ve Esc çalışıyor; "!" ve paylaşım adacıkları ayrılıp geri eriyor, büyükken ikisi birden yanında; durgunken hiç çizim yok. Izgaralar `target/karsilastirma/l6/island-lib/`.
  - Elle denemen gereken (kurulu sürümle, bir terminalde):
    1. `agentwm-shell --gallery island 300,120` (kapatmak için terminalde Ctrl+C).
    2. Adanın üstünde fareyi gezdir ve bas; Message, List, Error (!), Sharing düğmeleriyle büyümeyi, listeyi (fare, oklar, rakam, Esc) ve adacıkları dene. Görünüş ve his kütüphanenin düğmeleri gibi mi?
- L7 (tasarım rehberi, `docs/TASARIM.md`): bütün arayüz tek kural kitabına bağlandı. Köşeler içten dışa eşmerkezli (listeli kaplar 24, popover 36, dialog 40, Alt-Tab paneli seçiciye göre); liste vurgusu kenardan 8 içeride, satırlar arasında boşluk yok; vurgu satırdan satıra hemen geçiyor, hiç iki satırı kaplamıyor ve kabın dışına taşmıyor; fare listeden çıkınca vurgu sönüyor, oklarla geri geliyor; fareyle gelinen vurgu nötr gri, klavyeyle gelinen temanın accent rengi (yazı beyaz), basılı satır bir ton koyu; menülerin ayrı rengi kalktı. Yazılar macOS ölçeğinde (gövde 13). Adanın içindeki × artık cam değil, düz ikon düğme; ada açıkken kendisi şişmiyor, yalnız içindekiler tepki veriyor. Dialog'un boşlukları 4'lük ızgarada.
  - Ajan testleri gösterdi: eşmerkezli köşe, ızgara, yazı ölçeği ve kontrast birim testleri; ada açılırken, satırdan satıra geçerken ve içerik değişirken (her karede) vurgunun tek olduğu, adanın 8 içeri dikdörtgeninde ve tek bir satırın içinde kaldığı; aynısı açılır seçim panelinde ve compositor'ın adasında; fare çıkınca 0,15 sn'de söndüğü, okla aynı satırda accent renginde geri geldiği; basılı satırın daha koyu olduğu; ada açıkken kendi hissinin kapalı olduğu; × düğmesinin camı olmadığı. Eski testler geçiyor. Izgaralar `target/karsilastirma/l7/tasarim/` (theme: bütün galeri sayfaları; island: compositor'ın adası; island-lib: kütüphanenin adası).
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Galeride (`agentwm-shell --gallery island 300,120`) ve gündelik kullanımda: yazılar küçüldü (gövde 13); okunur ve dengeli mi?
    2. Bir ajandan masaüstü izni iste, oklarla gez: accent renkli vurgu ve beyaz yazı hoş mu?
    3. Galerideki seçim kutusu ve menülerde fareyi satırlar üstünde gezdir, sonra dışarı çık: köşeler ve vurgu artık uyumlu mu?
- L7b (accent duvar kağıdından, rehberin açık soruları kapandı, `docs/TASARIM.md` §9–10): accent artık duvar kağıdının baskın canlı rengi (canlı renk yoksa sistem mavisi); slaytta her yeni resimle değişiyor. Listenin başlangıç satırı baştan accent renginde; accent üstündeki yazı okunacak şekilde siyah ya da beyaz. compositor'ın adasında (izin sorusu, hata ×) fare hover'ı ve basılı hâli var; yalnız senin faren. Alt-Tab seçicisi aşmadan kayıyor. Arama paleti açılınca köşesi 24.
  - Ajan testleri gösterdi: baskın renk seçici (çoğu mavi + biraz kırmızı → mavi, gri → sistem mavisi, renkli geçiş → en geniş bant), açık/koyu accent'te yazı kontrastı ≥ 4,5, ajan imleci ve MCP tıklamaları adada hover/basılı hâl üretmiyor ve izin veremiyor, senin farenle satır nötr parlıyor, çıkınca sönüyor, okla accent geri geliyor; Alt-Tab seçicisi hedefi ve paneli hiç geçmiyor; arama köşesi kapalı 24 kapsül, açık 24. Izgaralar `target/karsilastirma/l7/tasarim2/`.
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Duvar kağıdı değişince (slayt, dakikada bir) ada listesinin, shell'in seçili satırlarının rengi resme uyuyor mu, hoş mu?
    2. Bir ajandan izin iste: "Bir kez" baştan renkli mi; fareyle satırların ve × düğmesinin parlaması doğru mu?
    3. Alt-Tab'da hızlıca ileri geri git: seçici hiç taşmadan, yumuşak kayıyor mu?
- L7c (seçim rengi nötr, duvar kağıdı accent'i kaldırıldı, `docs/TASARIM.md` §10): klavyeyle seçilen satır (listenin başlangıç satırı dahil) artık renksiz: koyu görünümde beyaza yakın dolgu ve koyu yazı, açıkta siyaha yakın dolgu ve açık yazı. Fare hover'ı eskisi gibi soluk nötr. Duvar kağıdından renk çıkaran kod ve GNOME accent ayarına yazma gitti; odak çerçevesi ve yapışma önizlemesi senin `theme.accent`'inde.
  - Ajan testleri gösterdi: seçim iki görünümde de tonsuz (R=G=B), hover'dan ve basılı hâlden açıkça güçlü, yazı kontrastı ≥ 4,5:1; kit listelerinde ve compositor adasında okla gelen satır bu renkte. Izgaralar `target/karsilastirma/l7/tasarim3/`.
  - Elle denemen gereken (oturumu yeniden açtıktan sonra):
    1. Bir ajandan izin iste: "Bir kez" baştan beyaza yakın (açık görünümde siyaha yakın) mı, oklarla gezince hoş duruyor mu?
    2. Galerideki seçim kutusu, menü ve arama paletinde oklarla gez: seçim nötr ve fare hover'ından belirgin mi?
