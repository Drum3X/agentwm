# Araştırma

Aşama 0'da (2026-12-10) yapılan araştırmalar. Her belge bir soruyu, yapılan denemeyi ve plana etkisini anlatıyor.

| Belge | Soru | Plana etkisi |
|---|---|---|
| [00-kwm-tasima.md](00-kwm-tasima.md) | kwm'den ne geliyor, ne kalıyor? | Saf crate'ler taşındı; compositor'ın ~7.000 satırı Aşama 1'de geliyor, ~4.500 satırı (KDE) gelmiyor. Plasma'sız kullanım için eklenecek protokoller listelendi. |
| [01-ikinci-seat.md](01-ikinci-seat.md) | Uygulamalar ikinci seat'ten gelen girdiyi kabul ediyor mu? | Qt 6, GTK 3-4, Firefox, foot ve X11 alıyor; Chrome ve Electron Wayland'de yalnızca ilk seat'i kullanıyor. GTK ve Firefox sonradan eklenen seat'i görmüyor; X11'de seat'ler tek odakta birleşiyor. Aşama 2 yolu belgede. |
| [02-at-spi.md](02-at-spi.md) | Ajan düğmeleri adlarıyla bulup basabilir mi? | Evet: Qt 6, GTK 4 ve Chrome'da çalışıyor, Chrome'da bir düğmeye imleç oynatmadan basıldı. Koordinatlar hep pencereye göre (`WINDOW`), eşleştirme pid ve başlıkla, yazı klavye yolundan. |
| [03-mcp.md](03-mcp.md) | MCP tarafı nasıl kurulmalı? | `rmcp` ile ayrı bir süreç (`agentwm mcp`), compositor'a soketle bağlı. Ekran görüntüleri compositor'da küçültülüyor. |
| [04-sanal-ekran.md](04-sanal-ekran.md) | Ajanın ekranı nasıl çalışır? | kwm'in ekransız çıkışları ve ekran dışı çizimi temel. Ajan ekranı diğer programlardan gizleniyor, yalnızca istekte çiziliyor. |
| [05-hazir-shell.md](05-hazir-shell.md) | Plasma'sız masaüstü hangi parçalarla kurulur? | Waybar, fuzzel, mako/swaync, swaylock/hyprlock, swayidle, grim, portal-wlr ve portal-kde. Elle yazılacak dört protokol: ext-workspace, wlr-foreign-toplevel-management, wlr-gamma-control, wlr-output-management. |
- [06-gozden-gecirme-ve-yenilikler.md](06-gozden-gecirme-ve-yenilikler.md): kod gözden geçirmesinde bulunan hatalar, benzer projeler (niri, Windows ajan çalışma alanı, Linux ajan araçları) ve yeni özellik önerileri (2026-12-11).
