# 03. MCP sunucusu

Soru: MCP tarafı nasıl kurulmalı: resmi Rust SDK'sı mı, Kioku'daki gibi kendi küçük çekirdeğimiz mi? Compositor'la nasıl konuşmalı?

## Seçenekler

| | `rmcp` (resmi Rust SDK) | Kendi çekirdeğimiz (Kioku gibi) |
|---|---|---|
| Durum | 3.13.0, 2026-12-09'da yayınlandı; modelcontextprotocol/rust-sdk | Kioku'da ~200 satır: JSON-RPC, protokol sürümü pazarlığı (2024-11-05 → 2025-11-25), araç listesi |
| Bağımlılık | tokio zorunlu | yok denecek kadar az |
| Kapsam | araçlar, şemalar, resim içeriği, ilerleme bildirimi, iptal, kaynak aboneliği | yalnızca yazdığımız kadar |
| Bakım | spesifikasyon değişince SDK güncelleniyor | her spesifikasyon değişikliğini biz izliyoruz |

## Karar

`rmcp`. Kioku'nun araçları kısa, metin döndüren çağrılardı; agentwm'in araçları resim döndürüyor, uzun süre bekleyebiliyor (`wait_for_window`), iptal edilebilmeli ve ileride olay aboneliği (Aşama 6) gerekiyor. Bunların hepsini elle yazmak, SDK'yı kullanmaktan daha fazla bakım demek.

tokio sorun değil, çünkü MCP sunucusu compositor'ın içinde değil:

```
MCP istemcisi (Claude Code, Codex, ...)
   │ stdio, MCP
agentwm mcp --agent claude          (ayrı süreç, tokio + rmcp)
   │ Unix soketi, agentwm-ipc (JSON satırları)
agentwm compositor                  (calloop, Smithay)
```

Bu ayrımın iki faydası daha var: AT-SPI çağrıları (02'ye bakın) compositor'ı bekletmiyor ve bir istemci MCP sunucusunu çökertirse compositor ayakta kalıyor.

## Ekran görüntüleri

- MCP'de resimler `image` içeriği olarak (base64 PNG ya da JPEG) dönüyor.
- Modeller büyük resimleri kendileri küçültüyor; tıklama koordinatları da o küçültülmüş resme göre olursa kayıyor. Bu yüzden ekran görüntüsünü compositor küçültecek (varsayılan olarak uzun kenar en fazla 1280 piksel), cevaba küçültme oranını yazacak ve araçlar koordinatı hangi ölçekte beklediğini açıkça söyleyecek. Kesin sınırlar istemciye göre Aşama 2'de ölçülecek.
- Ajan ekranının varsayılan boyutu bu yüzden 1280×800: küçültme gerekmiyor, koordinatlar birebir. Aşama 2'de iki boyut da görev testleriyle karşılaştırıldı (DENEME 2.6): üç görevin hepsi iki boyutta da başarılı, adım sayısı ve maliyet benzer (Dolphin'de menüden açılan pencereye odak verilmemesi hatası 16b4cba'da düzeltildikten sonra; öncesinde 1280×800'de iki kat adım atıyordu). 1920×1080'de ekran görüntüsü 1280 piksele küçültülüyor ve ajan koordinatları cevaptaki oranla çarpıyor; bu da sorunsuz çalıştı, ama daha basit olduğu için varsayılan 1280×800 kaldı.

## Kimlik

`agentwm mcp --agent <ad>` bağlanırken compositor'a adını söylüyor; izinler ve işlem kaydı bu ada bağlı. Aynı kullanıcı olarak çalışan her program sokete bağlanabildiği için bu ad bir güvenlik kanıtı değil, bir etiket (ROADMAP 3.3, güvenlik sınırı).
