# 07. Kendi shell'imiz hangi araçla yazılır?

Soru: Aşama 7'deki shell (panel, başlatıcı, bildirimler, kilit ekranı, OSD, hızlı ayarlar...) neyle çizilsin? Ölçüt sırası kullanıcının kararlarından geliyor: görsellik ve animasyonlar en önemlisi, bütün parçalar tek tasarım dilinde, agentwm shell olmadan da tek başına kullanılabilir kalıyor, shell durumunu ajan API'sine veriyor.

Tarih 2026-12-12. Sürüm bilgileri paket listelerinden ve crate belgelerinden; birkaçı kesin doğrulanamadı, yanlarında yazıyor.

## Önce: compositor'ın içinde mi, ayrı programlar mı?

| | Compositor içinde | Ayrı layer-shell programları |
|---|---|---|
| Animasyon | En tutarlı: aynı yay animasyonları, aynı bulanıklık, aynı karede | Her program kendi animasyonunu çiziyor; açılış/kapanış geçişlerini compositor ekleyebiliyor |
| Çökme | Shell'deki bir hata bütün oturumu düşürüyor | Yalnızca o parça çöküyor, yeniden başlıyor |
| Yazı, metin kutusu, erişilebilirlik | Hepsini kendimiz yazmamız gerekiyor (yazı dizgisi, imleç, seçim, ekran okuyucu) | Araç takımında hazır |
| Tek başına WM ilkesi | Shell compositor'a gömülü; ilkeye ters | Shell ayrı bileşen, isteyen kullanmıyor |
| Ajan API'si | Doğrudan | agentwm IPC'si üzerinden (zaten var) |

Sonuç: shell ayrı programlar olarak yazılıyor. Compositor'ın kendi çizdiği şeyler (Alt-Tab, ileride overview, izin soruları, paylaşım etiketi) içeride kalıyor ve aynı `[theme]` ayarını kullanıyor. Shell de renkleri, köşe yuvarlaklığını, yazı tipini ve animasyon sürelerini agentwm'den IPC ile alıyor. Böylece iki taraf tek tasarım dilinde kalıyor.

## Seçenekler

### 1. Quickshell (QML, Qt Quick)
- Ne: masaüstü shell'i yazmak için bir araç takımı; arayüz QML ile yazılıyor, Quickshell çiziyor ve dosya değişince canlı yeniliyor. Kendi tasarımı yok, Waybar gibi hazır bir program değil: bütün görünüm bizim kodumuz.
- Artısı: bugün en güzel görünen bağımsız shell'ler bununla yapılıyor (DankMaterialShell, Noctalia ve diğerleri). Qt Quick'in animasyonları ve gölge/bulanıklık efektleri güçlü. PipeWire (ses), MPRIS (medya), sistem tepsisi, bildirim sunucusu, PAM (kilit ekranı şifresi), Bluetooth hazır geliyor; bunları kendimiz yazmıyoruz.
- Eksisi: Rust değil (QML ve JavaScript); Qt bağımlılığı geliyor. Quickshell'in Hyprland ve Sway için hazır eklentileri var, agentwm için çalışma alanı ve pencere bilgisini IPC'den kendimiz bağlarız.
- Durum: Arch, Fedora ve Debian paketliyor; Arch'ta 0.3.1 (bir rehbere göre 0.3.2 Ekim 2026).

### 2. iced (Rust) + iced_layershell
- Ne: Rust'ın en olgun arayüz kütüphanelerinden; System76'nın COSMIC masaüstü (paneli, uygulamaları) bunun üstüne kurulu.
- Artısı: her şey Rust; agentwm'in kendi crate'lerini (IPC türleri, tema) doğrudan kullanır. GPU ile çiziyor. `iced_layershell` (0.18) panel, açılır pencere ve kilit yüzeylerini destekliyor.
- Eksisi: animasyon desteği Qt Quick'ten zayıf; yumuşak geçişleri çoğunlukla kendimiz yazarız. Ses, tepsi, bildirim sunucusu, PAM gibi bütün entegrasyonları Rust crate'leriyle kendimiz bağlarız; iş belirgin şekilde daha uzun.

### 3. Slint (Rust) + layer-shika
- Ne: bildirimsel bir tasarım dili (.slint dosyaları) olan Rust arayüz kütüphanesi.
- Artısı: animasyonlar dilin içinde (`animate`), tasarım dosyaları okunaklı; Rust.
- Eksisi: Slint'in kendi layer-shell desteği yok. Topluluk crate'i `layer-shika` kendi deyişiyle erken geliştirmede, üretime hazır değil. Entegrasyonları yine kendimiz yazarız.

### 4. GTK4 + gtk4-layer-shell (Rust gtk-rs ya da Astal/AGS)
- Ne: GNOME'un araç takımı; Waybar ve AGS ile yapılmış birçok shell bunu kullanıyor.
- Artısı: çok olgun; metin kutuları, erişilebilirlik, CSS ile tema.
- Eksisi: animasyonlar CSS geçişleriyle sınırlı; GTK'nin kendi görünümünden tamamen kurtulmak zahmetli. "Diğer WM'lerden üstün görsellik" hedefi için tavanı düşük.

## Öneri

**Quickshell.** Hedef görsellik ve hız: Qt Quick bugün bu iş için en yüksek tavanı veriyor ve ses, tepsi, bildirim, kilit ekranı gibi parçaların altyapısı hazır geldiği için vakit tasarıma gidiyor. Kod ajanlar tarafından yazıldığı için QML'in Rust olmaması bir engel değil. Dış araç yasağının sebebi (farklı programların farklı tasarımı) burada yok: Quickshell yalnızca çiziyor, her pikseli biz belirliyoruz.

İkinci seçenek **iced**: her şeyin Rust olması ve Qt'nin gelmemesi daha önemliyse. Bedeli daha uzun bir Aşama 7 ve daha zayıf animasyonlar.

Seçim kullanıcıda. Seçildikten sonra ilk iş: örnek alınacak tasarımları derleyip panelin taslağını ekran görüntüsüyle göstermek.

## Karar (kullanıcıyla tartışıldı, 2026-12-12)

Yukarıdaki öneriler aşıldı. Kullanıcının istekleri: masaüstü ortamı kadar uyumlu, kendi başına bir ortam; liquid glass malzeme; Apple'ın damla gibi ayrılan açılır pencereleri; küçük adalar ve ortada Dynamic Island benzeri bir ada; bağımlılıklar olabildiğince az; uzun çalışmaya razı.

Bundan çıkan yapı:

- Büyük DE'ler (KDE, COSMIC, Xfce) compositor'ı ayrı, shell'i ve ortamın pencerelerini tek araç takımıyla yazıyor; GNOME shell'i compositor'ın içine koyuyor, ama o zaman shell'deki bir hata oturumu düşürüyor ve compositor tek başına kullanılamıyor. agentwm KDE ve COSMIC yolunu izliyor.
- Cam ve damla birleşmesi compositor'da: Wayland'de bir program arkasında ne olduğunu göremiyor (Quickshell shell'leri bu yüzden duvar kağıdı kopyasıyla taklit ediyor) ve ayrı yüzeyler arasındaki boyunu yalnızca compositor görüyor.
- Hazır araç takımları (GTK, Qt, iced) kendi animasyon döngülerini yönetiyor; compositor'la kare kare eşzamanlı şekil değişimi onlarla zorlanarak olur. Bu yüzden shell kendi küçük arayüz kütüphanemizle yazılıyor.
- Bu kütüphane yazması gerçekten zor ve standart olan parçaları dışarıdan alıyor (Wayland bağlantısı, xkbcommon, ttf-parser, rustybuzz, zbus), gerisini kendisi yazıyor. Çizim compositor'la ortak bir crate'te (`agentwm-gfx`), OpenGL ES ve SDF shader'larıyla.
- GNOME uygulamaları (libadwaita) dışarıdan tema almıyor; ortam onlara portal üzerinden koyu/açık tercihi, vurgu rengi ve yazı tipini iletiyor.

Adımlar ROADMAP'te Aşama 7.1–7.5 olarak.

## Kaynaklar

- [Quickshell, Arch paketi](https://archlinux.org/packages/extra/x86_64/quickshell/), [Quickshell nedir](https://www.starryhope.com/linux/what-is-quickshell/), [DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell)
- [iced_layershell](https://docs.rs/iced_layershell), [libcosmic](https://www.github.com/pop-os/libcosmic)
- [Slint layer-shell tartışması](https://github.com/slint-ui/slint/discussions/1765), [layer-shika](https://docs.rs/crate/layer-shika/latest)
- [liquid-glass (React ve WebGL, MIT)](https://github.com/bilalgursen/liquid-glass)
