# agentwm

Rust ve Smithay ile yazılan, hiçbir masaüstü ortamına bağlı olmayan bir Wayland compositor. İki hedefi var: kaydırmalı, dikey şerit, master-stack, dwindle, monocle ve floating düzenleriyle günlük kullanılacak bir tiling pencere yöneticisi olmak ve ajanların kendi MCP sunucusu üzerinden kullanabildiği bir masaüstü olmak. Ajanlar pencereleri yapısal olarak görüyor, kendi sanal ekranlarında çalışıyor, kullanıcının pencerelerine yalnızca izinle giriyor.

Durum: Aşama 0 (hazırlık ve araştırma) tamamlandı ve onaylandı. Aşama 1 (kwm'den taşıma ve iç içe temel) tamamlandı ve onaylandı, Aşama 2 (ajan API'si v1) sürüyor. Plan: [docs/ROADMAP.md](docs/ROADMAP.md).

Mimarinin bir kısmı [kwm](https://github.com/Drum3X/kwm) projesinden geliyor. `agentwm` geçici bir ad.

Lisans: GPL-3.0-or-later.

## Denemek

Kod yalnızca dev shell'de derleniyor (`nix develop`). İç içe, yani mevcut oturumun içinde bir pencere olarak açmak için:

```bash
scripts/run --config docs/ic-ice.toml
```

İç içe çalışırken `Mod` tuşu Alt. Kısayolların hepsi `crates/agentwm-config/src/default.toml` dosyasında açıklamalarıyla yazıyor; elle denenecekler [docs/DENEME.md](docs/DENEME.md)'de.

## Ajanlar

Config'teki her ajanın (`[agents] names`, varsayılan `["claude"]`) kendi görünmeyen ekranı, imleci ve klavye odağı, Wayland soketi ve DBus oturumu var. Ajanın başlattığı programlar yalnızca o ekranda açılıyor ve kullanıcının odağına dokunmuyor. Ajan ekranında her program ekranı doldurarak (monocle) açılıyor; boyut ve düzen config'te `[agents] screen` ve `[agents] layout`.

Claude Code'a bağlamak:

```bash
claude mcp add -s user agentwm -- ~/Projects/agentwm/target/run/agentwm mcp --agent claude
```

`agentwm mcp` çalışan agentwm'i kendisi buluyor (birden çok varsa `--socket` ya da `AGENTWM_SOCKET`). Ajanın araçları: pencere, ekran ve çalışma alanı listesi, pencere ya da ekran görüntüsü, program başlatma, tıklama, sürükleme, kaydırma, tuş ve Türkçe metin yazma, odak, kapatma, pencere yöneticisi eylemleri, pencere ve sakinlik bekleme, kullanıcıya bildirim. Erişilebilirlik ağacından da okuyabiliyor: pencerenin düğmeleri, menüleri ve metin alanları adları ve konumlarıyla (`ui_tree`, `find_element`), öğeye imleci oynatmadan basma (`element_action`) ve öğe bekleme (`wait_for_element`).

- `Mod+Escape`: bütün ajanları anında durdurur; tekrar basınca devam ederler. Devam ettirmeyi yalnızca senin klavyen yapabilir.
- `Mod+A`: ajanın ekranını sağ alt köşede küçük gösterir; tekrar basınca sıradaki ajana geçer, sonra kapanır.
- `Mod+Shift+A`: ajanın ekranını devralır; klavye ve fare ajanın penceresine gider, ajan bekler. Tekrar basınca geri verir.
- `agentwm msg agent-log claude`: ajanın son işlemleri. Tam kayıt `~/.local/state/agentwm/agents/claude.jsonl` dosyasında.

Ajan görev testleri gerçek bir Claude Code'u yalıtılmış bir agentwm'de Kate, Dolphin ve Konsole ile çalıştırıp sonucu dosyadan kontrol ediyor; sonuçlar `tests/agent-tasks/results.jsonl` dosyasına ekleniyor:

```bash
scripts/agent-tasks [--screen 1920x1080] [görev...]
```
