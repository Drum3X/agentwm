# Deneme listeleri

Her aşamanın sonunda kullanıcının kendi elleriyle yapacağı kontroller.

## Aşama 0

Bu aşamada çalışan bir program yok; kontrol edilecek şey geliştirme ortamı ve belgeler.

1. Terminalde proje klasöründe:

   ```bash
   nix develop -c cargo test --workspace
   ```

   Beklenen: sonunda hata yok, bütün `test result` satırları `ok` (62 test).
2. [docs/research/README.md](research/README.md) tablosunu oku. Her satırdaki "plana etkisi" sana mantıklı geliyor mu?
3. [docs/ROADMAP.md](ROADMAP.md) içinde Aşama 1'in parçalarına bak (1.1-1.5). Sıra ya da kapsam değişecekse söyle.
