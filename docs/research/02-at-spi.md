# 02. AT-SPI (erişilebilirlik ağacı)

Soru: ajan, uygulamaların düğmelerini, metin alanlarını ve menülerini adlarıyla bulup onlara koordinat tahmin etmeden basabilir mi? Wayland'de bunlar hangi pencereye ait ve hangi koordinatlarla geliyor?

## Deneme (2026-12-10)

Yalıtılmış ortam: geçici `HOME` ve `XDG_RUNTIME_DIR`, ayrı bir DBus oturumu (`dbus-run-session`), kendi AT-SPI veri yolu (`at-spi-bus-launcher`, `at-spi2-registryd`) ve kwm'in ekransız backend'i. İçinde Kate (Qt 6), gtk4-demo-application (GTK 4) ve Google Chrome açıldı; ağaçlar Python + `Atspi` (at-spi2-core 2.62) ile okundu.

| Uygulama | Ağaçta görünme | Düğüm sayısı | Görünen öğeler | Eylem |
|---|---|---|---|---|
| Kate (Qt 6) | `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1` ile | 609 (322 eylemli) | "New File", "Open File...", "+100" gibi adlı düğmeler doğru konumlarıyla | "Press", "Set Focus" |
| GTK 4 | kendiliğinden | küçük | menüler (File, Edit), metin alanı, araç çubuğu düğmeleri | "click", metin alanında pano eylemleri |
| Chrome | `org.a11y.Status.IsEnabled = true` ve `--force-renderer-accessibility` ile; bayrak olmadan hiç görünmedi | tarayıcı arayüzü + sayfa içeriği | "Back", "Reload", adres çubuğu, sayfadaki `<button>` | "press", "doDefault" |

**Eylem denemesi:** Chrome'daki sayfada `onclick` ile başlığı değiştiren bir düğmeye AT-SPI üzerinden `do_action(0)` dendi. Compositor'ın pencere listesinde başlık "tiklandi" oldu. Yani ajan, imleci hiç oynatmadan ve koordinat bilmeden web sayfasındaki bir düğmeye basabiliyor.

Ağacı baştan sona gezmek Kate'te 0,2 saniye, Chrome ve GTK 4'te 0,05 saniyenin altında sürdü.

## Bulgular

1. **Koordinatlar pencereye göre.** Wayland'de uygulamalar ekrandaki yerlerini bilmiyor. `WINDOW` türündeki koordinatlar üç uygulamada da doğruydu. `SCREEN` türü Qt ve Chrome'da pencereye göre değerler verdi, GTK 4'te tamamen anlamsızdı (hep 0,0). **Hep `WINDOW` kullanılacak**; ekrandaki yere compositor kendi pencere konumunu ekleyerek çevirecek.
2. **Pencereyle eşleştirme pid ve başlıkla yapılabilir.** AT-SPI her uygulamanın pid'ini veriyor; uygulamanın üst düzey `frame` öğesinin adı pencere başlığıyla aynı ("Welcome — Kate"). kwm'in pencere listesinde pid yoktu; compositor Wayland istemcisinin kimlik bilgisinden (`SO_PEERCRED`) pid'i alıp listeye eklemeli. Aynı pid'in birden fazla penceresi varsa başlık ayırıyor; başlıklar da aynıysa (iki boş tarayıcı penceresi) sıra ve boyutla eşleştirme gerekiyor.
3. **Erişilebilirliği açmak için iki şey yeter:** ajanın oturumunda `org.a11y.Status.IsEnabled` özelliği `true` yapılıyor (ekran okuyucuların yaptığı gibi) ve ajanın başlattığı programlara `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1`, `ACCESSIBILITY_ENABLED=1` veriliyor; Chromium tabanlı programlara `--force-renderer-accessibility` ekleniyor. Electron uygulamaları da Chromium bayrağını kabul ediyor (Aşama 3'te ayrıca denenecek).
4. **Adsız simge düğmeleri var.** Kate'in ve GTK 4'ün araç çubuğundaki bazı simge düğmelerinin adı boş. Ajan bunlar için ekran görüntüsüne başvurmalı; `ui_tree` cevabı her öğenin konumunu verdiği için görüntüyle eşleştirmek kolay.
5. **Metin yazma AT-SPI ile güvenilir değil.** Chrome'daki `<input>` alanı düzenlenebilir metin arayüzü (EditableText) sunmadı. Yazı her zaman compositor'ın klavye yolundan gönderilecek; AT-SPI yalnızca bulma, odaklama ve düğmelere basma için.
6. **Gizli öğeler ağaçta duruyor.** Kate'in ağacında kapalı paneller ve menüler de var (boyutları 0). Ajana yalnızca `SHOWING` ve `VISIBLE` durumundaki öğeler gönderilecek, yoksa ağaç gereksiz büyüyor.

## Rust tarafı

`atspi` crate'i (0.30, zbus üzerinde; zbus kwm'de zaten kullanılmıştı). AT-SPI köprüsü compositor'ın içinde değil, `agentwm-mcp` sürecinde ya da ayrı bir görevde çalışmalı: yavaş ya da donmuş bir uygulama AT-SPI çağrısını saniyelerce bekletebilir ve bu compositor'ı dondurmamalı.

## Deneme sırasında öğrenilen

`dbus-run-session` ile açılan özel DBus oturumu, kendi başlattığı servislere (portal, kwallet) **dbus-daemon'un kendi ortamını** veriyor. İlk denemede ortam `dbus-run-session`'dan sonra değiştirildiği için bu servisler gerçek `HOME` ve gerçek Wayland bağlantısıyla açıldı. Doğrusu, ortamı `dbus-run-session`'dan **önce** temizlemek (`env -i ... dbus-run-session -- ...`). İkinci denemeden itibaren böyle yapıldı.

## Aşama 3'te yapılanlar ve öğrenilenler (2026-12-11)

Köprü `atspi` crate'i yerine doğrudan zbus 5 ile yazıldı. Gereken çağrılar az (GetChildren, GetRoleName, GetState, GetInterfaces, GetRelationSet, GetExtents, GetActions, DoAction, GetText, GrabFocus); her biri 3 saniyelik zaman aşımıyla çalışıyor. Böylece donmuş bir program yalnızca o çağrıyı başarısız yapıyor. Köprü `agentwm mcp` sürecinde çalışıyor ve compositor'ı hiç bekletmiyor.

Ajanın kendi D-Bus oturumunda AT-SPI veri yolu şöyle kuruluyor:

- Sistemde `org.a11y.Bus` servis dosyası yok. agentwm her ajan için bu dosyayı kendi dizinine yazıyor; ajanın dbus-daemon'u dosyayı `XDG_DATA_DIRS` üzerinden buluyor.
- at-spi2-core 2.62.1'in `at-spi-bus-launcher`'ı, kendi kullanım metninde yazan `--a11y=1` bayrağını verince kullanım hatasıyla kapanıyor. Bu yüzden "erişilebilirlik açık" anahtarı (`org.a11y.Status.IsEnabled`) MCP sürecinden D-Bus ile açılıyor. Bu her `launch`'tan önce yapılıyor; yoksa ilk açılan Qt programı ağaca geç katılıyor.
- Launcher varsayılan olarak dbus-broker kullanıyorsa kayıt servisini (registryd) systemd üzerinden açmaya çalışıyor ve özel oturumda düşüyor ("unit failed"). `ATSPI_DBUS_IMPLEMENTATION=dbus-daemon` ile düzeliyor.
- IsEnabled GSettings'e yazılıyor. `GSETTINGS_BACKEND=memory` verilmezse kullanıcının gerçek dconf ayarı değişirdi.
- Launcher veri yolu soketini `XDG_RUNTIME_DIR` altında açıyor. Her ajana ayrı bir dizin veriliyor, yoksa iki ajan aynı soketi kullanmaya çalışırdı.
- Nix geliştirme kabuğunun `LD_LIBRARY_PATH`'i sistemdeki dbus-daemon'u kırıyor (`LIBDBUS_PRIVATE_1.16.2 not found`). Ajanın D-Bus oturumu bu değişken olmadan başlatılıyor.

Araç takımlarına göre farklar:

- **Qt (KWrite):** pencere koordinatları açılır menüler dahil doğru; ağaçtaki konuma tıklamak doğru düğmeye basıyor. Ağaç yaklaşık 40 ms'de geliyor. Durum çubuğundaki birkaç düğme "focused" görünüyor; bu zararsız.
- **GTK 4:** menü öğelerinin adı boş. `labelled-by` ilişkisi bir etikete gösteriyor ama onun adı da boş; metin etiketin altındaki öğede. Köprü üç basamağa kadar iniyor. Açılır menüler boyutu 0 olan bir sarmalayıcının içinde, bu yüzden "boyutu 0 olan öğeleri at" kuralı içinde görünen bir şey olan öğeleri tutuyor. Açılır menü koordinatları yaklaşık 10 px kayık. `GrabFocus` "NotSupported" dönüyor; `element_action` bu durumda öğenin ortasına tıklıyor.
- **Chrome:** `--force-renderer-accessibility` ile sayfa öğeleri ağaçta; bir sayfa düğmesine `DoAction` ile basıldı.
