# 01. İkinci seat

Soru: ajana ayrı bir seat (kendi imleci ve klavye odağı) verildiğinde uygulamalar o seat'ten gelen fare ve klavye olaylarını kabul ediyor mu?

## Kısa sonuç

- Qt 6, GTK 4, GTK 3, Firefox ve foot ikinci seat'ten gelen tıklamayı, tekerleği ve yazıyı (Türkçe karakterler dahil) alıyor. Kullanıcının odağı ve klavyesi bu sırada hiç bozulmuyor.
- GTK 3, GTK 4 ve Firefox yalnızca kendileri açılırken var olan seat'leri kullanıyor; sonradan eklenen seat'i görmezden geliyor. Qt, foot ve X11 sonradan eklenen seat'i de kullanıyor.
- Chrome ve Electron Wayland'de yalnızca ilk seat'i (kullanıcınınkini) kullanıyor; ikinci seat'ten hiçbir şey ulaşmıyor.
- X11 programları (xwayland-satellite üzerinden) ikinci seat'i alıyor, ama X11'de tek bir odak var: ajan bir X11 penceresine yazdıktan sonra kullanıcının kendi X11 penceresine bastığı tuşlar ajanın penceresine gidiyor.

## Ölçüm (2026-12-10, agentwm'de)

### Nasıl ölçüldü

agentwm'e IPC ile ikinci seat açma eklendi (`add-seat`, `seat-input`, commit f6f01b4). Bu seat'in kendi imleci ve klavye odağı var. Girdisi doğrudan programlara gidiyor: kısayolları çalıştırmıyor, pencere taşımıyor, kullanıcının odağını değiştirmiyor, çizilen imleci değiştirmiyor. Bunu bir uçtan uca test gösteriyor (`a_second_seat_reaches_programs_without_touching_the_users_focus`): ajandan gelen Mod+Q pencereyi kapatmıyor, Mod+sürükleme pencereyi taşımıyor.

Ölçüm ekransız agentwm'de yapıldı, gerçek oturumdan tamamen ayrı: geçici HOME ve XDG dizinleri, kendi D-Bus oturumu (`env -i` + `dbus-run-session`), Chrome'da `--password-store=basic`. Klavye düzeni Türkçe Q.

Her uygulamada aynı adımlar:

1. Ekranda iki pencere: denenen uygulama ve "kullanıcının penceresi" (her seat'ten gelen olayı dosyaya yazan küçük bir test programı). Kullanıcının penceresi odakta.
2. Ajan seat'i denenen pencereye tıklıyor, tekerleği çeviriyor ve `ağüşıiöçİ` yazıyor.
3. Sonuç programın kendisinden okunuyor: kdialog, zenity ve yad yazılanı çıktıya basıyor; tarayıcılarda test sayfası tıklama, tekerlek ve yazıyı pencere başlığına yazıyor; foot ve xterm ham girdiyi ve fare raporlarını dosyaya yazıyor; Kate'te ekran görüntüsüne bakıldı.
4. Kullanıcının penceresi hâlâ odakta mı, ajanın olaylarından ona bir şey gitti mi, kullanıcı tuşa basınca tuş ona gidiyor mu, kontrol edildi.

Her uygulama iki sırayla denendi: seat uygulama açılmadan önce eklenmiş ve uygulama açıkken sonradan eklenmiş.

### Sonuçlar

| Uygulama (sürüm) | Seat önceden varsa | Seat sonradan eklenince | Kullanıcının odağı ve klavyesi |
|---|---|---|---|
| Qt 6.12 (kdialog ve Kate 26.08.3) | Tıklama, tekerlek, yazı: çalışıyor | Çalışıyor | Bozulmadı |
| GTK 4.24 (zenity 4.2.2) | Tıklama ve yazı çalışıyor (tekerlek denenmedi) | Çalışmıyor: seat'e hiç bağlanmıyor | Bozulmadı |
| GTK 3.24 (yad 15.0) | Tıklama ve yazı çalışıyor (tekerlek denenmedi) | Çalışmıyor | Bozulmadı |
| Firefox 161 | Tıklama, tekerlek, yazı: çalışıyor | Çalışmıyor | Bozulmadı |
| Chrome 157 (Wayland) | Çalışmıyor: yalnızca ilk seat'e bağlanıyor | Çalışmıyor | Bozulmadı (ajan girdisi hiç ulaşmıyor) |
| Electron 45.3 (Wayland) | Çalışmıyor: Chrome ile aynı | Çalışmıyor | Bozulmadı |
| foot 1.28 | Tıklama, tekerlek, yazı: çalışıyor | Çalışıyor | Bozulmadı |
| X11: xterm 412 ve Chrome X11 modunda (xwayland-satellite 0.8.3) | Tıklama, tekerlek, yazı: çalışıyor | Çalışıyor | Wayland pencereleri bozulmadı; kullanıcının X11 penceresi bozuldu (aşağıda) |

Türkçe karakterler çalışan her uygulamada doğru geldi.

### Ayrıntılar

- **GTK ve Firefox:** protokol günlüğünde yeni seat'in duyurusu programa ulaşıyor, ama program ona bağlanmıyor. Program açılırken iki seat varsa ikisine de bağlanıyor ve ikisi de sorunsuz çalışıyor.
- **Chrome ve Electron:** Chrome'un kendi Wayland bağlantısı listedeki ilk seat'e bağlanıyor, diğerlerine hiç bağlanmıyor. Aynı sayfada kullanıcının seat'i çalışıyor. Chrome'un içinde yüklenen GTK ayrı bir bağlantı açıp iki seat'e de bağlanıyor, ama pencereler o bağlantıya ait olmadığı için bunun bir faydası yok.
- **X11:** xwayland-satellite bütün seat'leri Xwayland'in tek imlecinde ve tek klavye odağında birleştiriyor. Denemede iki xterm vardı: biri kullanıcının (odakta), biri ajanın. Ajan kendi xterm'ine yazdıktan sonra kullanıcının bastığı tuşlar da ajanın xterm'ine gitti; agentwm ise kullanıcının penceresini odakta gösteriyordu. Kullanıcının Wayland pencereleri bundan etkilenmiyor.
- **İmleç:** ekranda yalnızca kullanıcının imleci çiziliyor; ajan seat'inin imleç isteği yok sayılıyor (kodla sağlanıyor, ekransız ekran görüntüsünde imleç olmadığı için görüntüyle doğrulanmadı).
- **Yan bulgu:** ölçüm sırasında Firefox'un agentwm'de hiç görünmediği ortaya çıktı. Firefox ilk çizimden önce "büyütülmüş aç" istiyor; buna verilen erken cevap pencerenin hiç yerleşmemesine yol açıyordu. Düzeltildi ve testi eklendi (commit 24398a4).

## Aşama 2 için yol

1. **Ajan seat'leri compositor açılırken açılıyor.** GTK ve Firefox sonradan eklenen seat'i görmediği için, ajan oturumu başlayınca seat açmak kullanıcının zaten açık olan GTK programlarında işe yaramaz. Başlangıçta sabit sayıda (ör. iki) ajan seat'i açılıyor, her ajan oturumu birini alıyor. Boşta duran seat'in maliyeti yok: odağı yok, imleci çizilmiyor.
2. **Ajanın başlattığı programlar yalnızca o ajanın seat'ini görüyor.** Ajan ekranının çıkışını gizlemek için gereken istemci başına süzgeç ([research/04](04-sanal-ekran.md)) seat'ler için de kullanılıyor. Böylece ajanın açtığı Chrome ya da Electron ilk ve tek seat olarak ajanınkini görüyor ve ajan girdisi ona ulaşıyor. Kullanıcı ajan ekranının kontrolünü devralınca, kullanıcının girdisi o ekrandayken ajanın seat'i üzerinden gönderiliyor ve bu sırada ajanın girdisi durduruluyor.
3. **Kullanıcının kendi Chrome ve Electron pencereleri:** bunlar yalnızca kullanıcının seat'ini kullanıyor. Ajan bunlara yedek yoldan giriyor: izinle ve görünür şekilde, kullanıcının seat'i üzerinden (bu sırada kullanıcının odağı kısa süre ajana geçiyor). Aşama 3'teki AT-SPI eylemleri (Chrome'da düğmeye imleçsiz basılabiliyor, [research/02](02-at-spi.md)) bu boşluğun çoğunu girdi göndermeden kapatıyor.
4. **X11:** kullanıcının X11 programlarını taşıyan xwayland-satellite yalnızca kullanıcının seat'ini görüyor; böylece ajanın girdisi kullanıcının X11 odağını bozamıyor. Ajanın başlattığı X11 programları için ajana ayrı bir xwayland-satellite (ayrı DISPLAY) açılıyor ve o yalnızca ajanın seat'ini görüyor. Kullanıcının X11 pencerelerine ajan yedek yoldan giriyor.

**Uygulama (Aşama 2.2):** Config'teki her ajan (`[agents] names`, varsayılan `["claude"]`) için compositor açılırken bir ekran (`AGENT-<ad>`), bir seat (`agent-<ad>`) ve ayrı bir Wayland soketi (`wayland-N-agent-<ad>`) açılıyor. Bir programın hangi ajana ait olduğu pid'den değil, bağlandığı soketten anlaşılıyor; programın alt süreçleri de aynı soketi kullandığı için ayrıca izlemek gerekmiyor. Smithay seat'ler için istemci başına süzgeç sunmadığından küçük bir ek gerekti; bu ek [Drum3X/smithay](https://github.com/Drum3X/smithay) fork'unun `agentwm` dalında (57e6972 üstüne tek commit: `SeatState::new_wl_seat_with_filter`). Smithay'in katkı kuralları yapay zekanın yazdığı PR metinlerini ve katkıcının anlamadığı kodu kabul etmediği için ek oraya gönderilmedi. Ajanın programları kendi D-Bus oturumunu da alıyor: kullanıcının açık Kate'i varken ajan Kate başlatınca, ajanın Kate'i kullanıcınınkine pencere açtırmak yerine kendi ekranında ayrı bir süreç olarak açılıyor (yalıtılmış oturumda denendi).

## Önceki deneme (sway, Aşama 0) ve neden geçersiz sayıldı

sway 1.12 ekransız (headless) modda iki seat'le (`seat0`, `seat1`) açıldı. İçinde Kate (Qt 6), zenity (GTK 4) ve Google Chrome çalıştı. Düğmelerin yeri AT-SPI'den alındı ve `swaymsg seat seat1 cursor set/press/release` ile tıklandı. Hiçbir uygulamada tıklama sonuç vermedi.

Aynı tıklamalar karşılaştırma için `seat0` ile tekrarlandığında da sonuç vermedi. Yani sorun ikinci seat'te değil, kurulumdaydı: ekransız sway'de hiçbir giriş aygıtı olmadığı için seat'ler istemcilere "farem var" demiyor, istemciler de fare nesnesi oluşturmuyor. Bu yüzden ölçüm kendi compositor'ımıza, Aşama 1'in son parçasına taşındı.
