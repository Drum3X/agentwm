# 04. Ajanın sanal ekranı

Soru: gerçek oturum açıkken, ekranda görünmeyen bir çıkış (ajanın ekranı) nasıl çalışır ve maliyeti ne olur?

## kwm'de zaten olanlar

- Ekransız backend (`backend/headless.rs`) ekranı olmayan çıkışlar oluşturuyor (`Output::new` + `create_global`). Pencereler bu çıkışlara yerleşiyor, uygulamalar normal çalışıyor.
- Uygulamalar ancak compositor "yeni kare çizebilirsin" (frame callback) dediğinde çiziyor. Ekransız backend bunu 16 ms'lik bir zamanlayıcıyla gönderiyor; gerçek bir ekranın yenilemesi yok.
- Ekran görüntüsü (`render.rs`, `screenshot`) her renderer'la çalışan genel bir kodla (`Offscreen` + `Bind` + `ExportMem`) ekran dışı bir tampona çiziyor. Gerçek oturumda iGPU'nun GL renderer'ıyla da aynı kod çalışıyor.

Yani sanal ekran, ekransız backend'deki çıkışların gerçek oturumun içinde de açılabilmesi demek. Yeni yazılacak kısım az.

## Tasarım

1. **Kare zamanlaması:** ajan ekranındaki pencerelere frame callback'ler bir zamanlayıcıyla gidiyor (varsayılan 30 Hz). Ajan bir şey yapmıyorsa (son işlemden beri birkaç saniye geçtiyse) hız düşüyor; böylece arka planda boşuna CPU ve pil harcanmıyor.
2. **Çizim yalnızca gerektiğinde:** ajan ekran görüntüsü istediğinde ya da kullanıcı önizlemeyi açtığında. Önizleme açıkken ajan ekranı bir dokuya (texture) çizilip kullanıcının ekranında bir pencere gibi gösteriliyor.
3. **Yer:** sanal çıkışlar ortak koordinat düzleminde gerçek ekranlardan uzağa konuyor; kullanıcının imleci kenardan kayarak oraya geçemiyor.
4. **Diğer programlardan gizleme:** her çıkış bir `wl_output` global'i ve bütün istemciler onu görüyor. Bu bir sorun: Waybar ve duvar kağıdı programları ajan ekranına da panel ve resim koyar, ekran paylaşımı penceresi ajan ekranını listeler. Smithay'de global'ler istemci başına filtrelenebiliyor; ajan ekranının `wl_output`'u yalnızca o ajanın başlattığı programlara gösterilecek. Hangi programın ajana ait olduğu bağlandığı Wayland soketinden biliniyor: her ajanın ayrı bir soketi var ve `launch` ile başlatılan program ile alt süreçleri ona bağlanıyor (Aşama 2.2; pid izlemek gerekmedi).
5. **Devralma:** kullanıcı kısayolla ajan ekranındaki çalışma alanını kendi monitörüne alabiliyor. O sırada ajanın girdisi duruyor; kullanıcı geri verince devam ediyor.

## Maliyet

Ölçüm Aşama 2'de: boşta bekleyen bir ajan ekranının CPU ve bellek kullanımı ve çizim süresi. Beklenti, çizim yalnızca istekte yapıldığı için boşta maliyetin zamanlayıcıdan ibaret olması.
