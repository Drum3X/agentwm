# 01. İkinci seat

Soru: ajana ayrı bir seat (kendi imleci ve klavye odağı) verildiğinde uygulamalar o seat'ten gelen fare ve klavye olaylarını kabul ediyor mu?

## Yapılan deneme (2026-12-10) ve neden geçersiz sayıldı

sway 1.12 ekransız (headless) modda iki seat'le (`seat0`, `seat1`) açıldı. İçinde Kate (Qt 6), zenity (GTK 4) ve Google Chrome çalıştı. Düğmelerin yeri AT-SPI'den alındı ve `swaymsg seat seat1 cursor set/press/release` ile tıklandı. Hiçbir uygulamada tıklama sonuç vermedi.

Aynı tıklamalar karşılaştırma için `seat0` ile tekrarlandığında da sonuç vermedi. Yani sorun ikinci seat'te değil, kurulumdaydı: ekransız sway'de hiçbir giriş aygıtı olmadığı için seat'ler istemcilere "farem var" demiyor, istemciler de fare nesnesi oluşturmuyor. Bu deneme ikinci seat hakkında bir şey söylemiyor.

## Karar

Ölçüm kendi compositor'ımızda yapılacak. Smithay'de bir seat'e aygıttan bağımsız olarak fare ve klavye eklenebiliyor (`Seat::add_pointer`, `add_keyboard`); kwm'in ekransız testleri de IPC ile sahte fare ve tuş olayı gönderiyordu. Bu yüzden ikinci seat'i eklemek Aşama 1'in sonunda küçük bir iş. Ölçüm Aşama 1'in son parçası olarak plana eklendi.

Ölçülecekler, her uygulama için (Qt 6, GTK 4, GTK 3, Firefox, Chrome, bir Electron uygulaması, foot, xwayland-satellite üzerinden bir X11 uygulaması):

1. İkinci seat'ten tıklama ve kaydırma ulaşıyor mu?
2. İkinci seat'e klavye odağı verilince yazı yazılabiliyor mu, Türkçe karakterler dahil?
3. Birinci seat'in (kullanıcının) odağı ve imleci bu sırada bozuluyor mu?

Sonuca göre ajan girdisi ya ikinci seat'ten (destekleyen uygulamalar) ya da yedek yoldan (ROADMAP 7. bölüm) gidecek. İkisi de aynı MCP araçlarının arkasında; ajan farkı görmüyor.
