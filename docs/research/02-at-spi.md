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
