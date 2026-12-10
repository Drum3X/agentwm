# agentwm

Rust ve Smithay ile yazılan, hiçbir masaüstü ortamına bağlı olmayan bir Wayland compositor. İki hedefi var: kaydırmalı, dikey şerit, master-stack, dwindle, monocle ve floating düzenleriyle günlük kullanılacak bir tiling pencere yöneticisi olmak ve ajanların kendi MCP sunucusu üzerinden kullanabildiği bir masaüstü olmak. Ajanlar pencereleri yapısal olarak görüyor, kendi sanal ekranlarında çalışıyor, kullanıcının pencerelerine yalnızca izinle giriyor.

Durum: Aşama 0 (hazırlık ve araştırma). Plan: [docs/ROADMAP.md](docs/ROADMAP.md).

Mimarinin bir kısmı [kwm](https://github.com/Drum3X/kwm) projesinden geliyor. `agentwm` geçici bir ad.

Lisans: GPL-3.0-or-later.
