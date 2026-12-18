<div align="center">

[English](README.md) | **Türkçe** | [Français](README.fr.md) | [Español](README.es.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md)

# CptnTrainer

**Windows için bağımsız bir oyun içi trainer.**

Enjekte edin, `F4`, `INSERT` veya kumandada `RB + A` tuşlarına basın ve oyunu tam bir oyun içi menüden kontrol edin.

![Platform](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Stars](https://img.shields.io/github/stars/CptnMathh/CptnTrainer?style=flat-square)
![Issues](https://img.shields.io/github/issues/CptnMathh/CptnTrainer?style=flat-square)

Bu proje işinize yarıyorsa lütfen bir yıldız bırakmayı düşünün. Çalışmanın devam etmesini sağlıyor.

Discord : [https://discord.gg/YJQW9bHbxh](https://discord.gg/3skm5dxXZq)

# DEMO

**[▶ Trainer'ı etkileşimli çevrimiçi demoda görün](https://cptnmathh.github.io/CptnTrainer/)**

Menünün tamamını burada önizleyebilirsiniz; gerçek hayatta para vermediği için kusura bakmayın... WIP

</div>

# PROJE ARTIK AÇIK KAYNAK, BİRLİKTE GELİŞTİRELİM !!
> [!WARNING]
> Tüm birleştirme istekleri (merge request) için şunları aklınızda tutun:
> Optimize edilmiş, çökmelere karşı güvenli, tüm portlarda çalışan olmalı; menü gezinmesi düzenli kalmalı ve şu mantık korunmalı: yararlı olanlar üstte, yararsız olanlar altta (gerekirse [WIP] etiketini eklemeyi ve tüm dillere çevirmeyi unutmayın).
> Birleştirme isteğinizde neyin nasıl yapıldığını açıklayın; ne yaptığınızı hızlıca anlamam için daha kolay olur.
---

## İçindekiler

- [Genel Bakış](#genel-bakış)
- [Kullanım](#kullanım)
- [Kumanda desteği](#kumanda-desteği)
- [Özellikler](#özellikler)
  - [Menü](#menü)
  - [Oyuncu](#oyuncu)
  - [NPC](#npc)
  - [Silah](#silah)
  - [Araç](#araç)
  - [Işınlanma](#işınlanma)
  - [Dünya](#dünya)
  - [Overlay panelleri](#overlay-panelleri)
  - [Injector](#injector)
- [Durum](#durum)
- [Geri bildirim](#geri-bildirim)

---

## Genel Bakış

CptnTrainer bağımsız bir injector'dır — trainer'ı kendi içinde taşıyan, çalışan bir oyuna yükleyen ve oyunun içinde doğrudan tam bir menü açan tek bir `.exe` (yaklaşık 110 MB).

- Değiştirilecek oyun dosyası yok.
- Oyun klasörüne dokunulmaz.
- Geleneksel bir kurulum gerekmez.
- Ayarlar, kayıtlı konumlar ve günlükler ayrı saklanır.
- Tam menü **İngilizce, Fransızca, İspanyolca, Türkçe, Basitleştirilmiş Çince ve Geleneksel Çince** dillerinde.

---

## Kullanım

0. `CptnTrainer-Injector.exe` dosyasını istediğiniz yere koyun — ihtiyacınız olan tek dosya budur (yaklaşık 110 MB: trainer içine gömülüdür, indirilecek ya da yanında tutulacak ayrı bir `.dll` yoktur). Yanında eski bir `CptnTrainer.dll` varsa silin: exe'nin yanındaki `.dll`, gömülü trainer'a göre önceliklidir.
1. `CptnTrainer-Injector.exe` dosyasını çalıştırın.
2. Ok tuşlarıyla çalışan oyun işlemini seçin.
3. Trainer'ı enjekte etmek için `Enter` tuşuna basın.
4. Oyun içi menüyü açın:

| Aygıt | Giriş |
|---|---|
| Klavye | `F4` veya `Insert` |
| Kumanda | `RB + A` |

> [!NOTE]
> Trainer'ın yazdığı tüm dosyalar (ayarlar, kayıtlı konumlar, günlükler) şurada saklanır:
>
> `%LOCALAPPDATA%\victory\CptnTrainer\`
>
> Ayarlar `CptnTrainer-Setting.toml` dosyasında tutulur — türlü değerleri ve bölümleri olan, elle düzenlenebilir, yapılandırılmış bir TOML dosyasıdır. Yazma işlemleri atomiktir (kayıt sırasında yaşanan bir çökme dosyayı asla kesip bozamaz), bozulmuş bir dosya kaybolmak yerine yedek olarak kenara alınır ve eski sürümlerin düz `key=value` dosyaları ilk açılışta otomatik olarak taşınır — hiçbir şey kaybolmaz.

---

## Kumanda desteği

**Otomatik** (varsayılan): ilk giriş karar verir. Bir XInput kumandası — Xbox kumandaları ve onları taklit eden her şey (Steam Input, DS4Windows) — oyunu XInput üzerinde tutar; XInput'un göremediği bir kumanda — Bluetooth veya USB ile bağlı PlayStation **DualSense**, DualShock 4, Switch Pro, **Steam Input veya DS4Windows gerekmeden** — ilk dokunuşta algılanır ve arka uç değişikliği oturumlar arasında hatırlanır. Klavye ve fare oyuncuları algılamanın bedelini ödemez: hiçbir kumanda yanıt vermezken saniyede yalnızca bir tarama yapılır.

`Ayarlar → Kumanda girdisi` yine de bir arka ucu zorlayabilir; anında, yeniden enjekte etmeye gerek kalmadan:

| Seçenek | Ne yapar |
|---|---|
| **Otomatik** | Yukarıdaki algılama. |
| **DualSens Controller** | İki arka uç birleştirilir: XInput kumandaları doğru XInput eşlemesini korur, diğer HID kumandalar Windows.Gaming.Input üzerinden yanıt verir. |
| **Xbox Kumandası** | Yalnızca XInput. |

- Menünün içinde her şey kumandayla çalışır: gezinme, açıp kapatmak için `RB + A`, favorileri yıldızlamak için sağ çubuğa tıklama, uygun ölü bölgelerle çubukla kaydırma.
- Kumandayı enjeksiyondan sonra takmakta sakınca yok — kumandalar sürekli olarak yeniden algılanır.

---

## Özellikler

### Menü

Sık kullanılan özellikler etrafında yeniden düzenlenmiş bir menü:

**Favoriler → Oyuncu → Araç → NPC → Silah → Işınlanma → Dünya → Hava Durumu ve Saat → Eğlence → Diğer → Ayarlar**

Gezinme, nasıl istersen öyle:

- **Klavye** — ok tuşları, Enter, Backspace ve Delete.
- **Kumanda** — D-pad ve A/B, favoriler için `Y`, açıp kapatmak için `RB + A`.
- **Fare** — tam destek: üzerine gelme, tıklama, tekerlekle kaydırma, kaydırıcılar. Diğer pencerelerinize yönelik tıklamalar normal şekilde geçer — trainer imlecinizi asla hapsetmez.

Yerleşik araçlar:

- **Arama** — `Ctrl+F` her yerden tüm hileleri, araçları, silahları ve yerleri arar.
- **Favoriler** — herhangi bir satırı `F3`, `F`, kumandanın `Y` tuşu veya fare orta tuşuyla yıldızlayın: sayfasında en başa çıkar, Favoriler sayfasına da düşer ve oturumlar arasında korunur.
- **Üç düzen** — klasik liste, kumanda için tasarlanmış simge çubuğu stili ve PC paneli (sütunlar, kaydırıcılar, önce fare).
- **Derin özelleştirme** — renk temaları, menü boyutu, satır yoğunluğu, opaklık, banner, anahtar stili ve canlı önizlemeli bir resim boyutu kaydırıcısı (%50–300).
- **Yüksek çözünürlüklü resimler** — araçlar, silahlar, NPC portreleri ve hayvanlar tam çözünürlüklü kaynaklardan çizilir, büyük boyutlarda bile keskin kalır.
- **Altı dil** — menünün tamamı (sayfalar, düğmeler, anahtarlar, yardım metinleri, seçenek değerleri) İngilizce, Fransızca, İspanyolca, Türkçe, Basitleştirilmiş Çince ve Geleneksel Çince. Simgeler dile göre değişmez.
- Menü açıkken oyun hiçbir şey almaz — klavye, fare ve kumanda girdilerinin tamamı süzülür (kumanda, oyunun tüm kumanda kaynaklarını birleştirdiği noktada maskelenir; XInput, SDL ve yerel HID kumandalar aynı şekilde kapsanır) — diğer uygulamalarınıza yönelik tıklamalar ve tuşlar ise çalışmaya devam eder.
- **Discord Rich Presence** — oyunu Discord durumunuzda gösterir: kimi oynadığınız, yaya olarak ya da ne sürdüğünüz, oyun içi saat. Varsayılan olarak açık, Ayarlar'da tek anahtar, Discord uygulamasının çalışması gerekir.
- **Girdi bedeli yok** — girdi süzme ve hook taramaları sıfır mikro takılma için tasarlandı: çizim yolunda ağır hiçbir şey çalışmaz ve siz oynarken fare asla trainer üzerinden geçirilmez.

### Oyuncu

- **Ölümsüzlük** — oyuncunun hasar almasını engeller.
- **Can ve zırh** — canı ve zırhı yeniler.
- **Görünmez** — oyuncu modelini gizler ve NPC tepkilerini engeller.
- **Sessiz** — NPC'lerin oyuncuyu tamamen görmezden gelmesini sağlar.
- **Ragdoll yok** — ragdoll etkilerini engeller.
- **Sınırsız dayanıklılık**.
- **Aranma seviyesi** — aranma seviyesini kontrol eder.
- **Karakter nitelikleri** — Lucia ve Jason'ın niteliklerini düzenleyin:
  - Maks. can
  - Maks. dayanıklılık
  - Maks. odak
  - Değerler 0 ile 100 arasında, 10'ar adımla.
- **Noclip** — dünyada serbestçe dolaşın.
  - Klavye kontrolleri.
  - Kumanda desteği: hareket için sol çubuk, dikey hareket için sağ çubuk ve tetikler.
- **Süper zıplama** — zıplama yüksekliğini bir basamaktan çatıya kadar ayarlayın: oyunun kendi zıplaması yakalanıp yukarı taşınır, iniş yumuşatılır ve düşme hasarı bu süre boyunca engellenir.

#### Vücut şekli

`Oyuncu → Karakter ve para → Vücut şekli` altında Jason ve Lucia için eksiksiz bir vücut editörü:

- Altı bölge sayfasında **36 ayrı kontrol** — Göğüs, Karın ve bel, Basen ve kalça, Bacaklar, Kollar ve omuzlar, Sırt ve boyun — bölge başına yağ ve kas, ayrıca makroların ulaşamadığı şekiller (göğüs boyutu/yüksekliği/aralığı/yuvarlaklığı, basen genişliği, kalça boyutu, biseps, triseps…).
- **Vücut yağı / Vücut kası makroları** — tek bir kaydırıcı kendi türündeki tüm kontrolleri birlikte hareket ettirir; ardından bölge sayfaları ince ayar yapar. Makro her zaman kendi türünün dürüst ortalamasını gösterir.
- Sol/Sağ ile canlı ayar, %5'lik adımlarla **-%100'den +%150'ye** — karakterin kendi şeklinin üzerine uygulanır; bu şekil bir kez yakalanır ve bir kaydırıcı sıfıra döndüğünde bölge bölge geri yüklenir.
- **Her şey oturumlar arasında, karakter başına korunur** — Jason'ın şekli ile Lucia'nın şekli birbirinden bağımsızdır, kaydırıcı oynar oynamaz ayar dosyasına yazılır; yeniden enjeksiyon şekillendirilmiş bir bedeni asla doğal sanmaz.
- **Vücudu sıfırla** — her iki karakterin tüm kaydırıcıları tek basışla sıfıra döner.
- Yalnızca Jason ve Lucia — değiştirilmiş bir model asla şekillendirilmez.

#### Para yönetimi

- **Nakit bakiye** — gösterilen sayı hedeftir; Enter onu oyunun kendi yerel ödül sistemi üzerinden eşitler.
- **Cash ve bankayı kilitle** — değerler artık kımıldamaz: oyun ne eklemeye ya da çıkarmaya çalışırsa çalışsın, dondurduğunuz sayı geri konur.
- **Banka bakiyesi** — **999.999.999 $**'a kadar, oyunun **kendi işlem sistemi** üzerinden yatırılır: belleğe elle hiçbir şey yazılmaz, yani para gerçektir — harcanabilir, ATM'den çekilebilir ve aile birikimlerine aktarılabilir; HUD ve telefon kendiliğinden izler. Enter hesabı gösterilen sayıya tamamlar; **bakiye burada yalnızca yükselir** — elle düşürmek, oyunun yeniden yüklemeye kadar banka işlemlerini reddetmesine yol açan şeyin ta kendisidir, bu yüzden bakiyeyi siz harcadıkça ya da aktardıkça oyunun kendisi düşürür. Hesabın kademe sınırı hikâyeyle birlikte büyür ve yatırma buna uyar. (Eski bir sürüm bakiyenizi elle yazdıysa, kaydı bir kez yeniden yükleyin; hesap yeniden temiz olur.)

### NPC

- **NPC olarak oyna** — Lucia ve Jason dahil, katalogdaki herhangi bir karakterin kontrolünü alın.
- **NPC oluştur** — katalogdan dünyaya kişiler oluşturun.
- **Doğru yapılmış beden değişimi** — bir bedeni bırakmak onu sıradan bir yayaya geri çevirir; başrol benzerleri dünyada ikiziniz gibi dolaşmak yerine temizlenir.
- **Beden değişimini kaydet** — değiştirdiğiniz bedeni isteğe bağlı olarak sonraki oturumda geri yükler. Anahtarı kapatmak kayıtlı tüm değişimleri anında siler. Lucia ve Jason'ın kendileri asla kaydedilmez — onlar oyunun başrolleridir, gerçek bir beden değişimi değil.
- **Korumalar** — koruma oluşturun, yönetin ve gönderin.
- **Eğlenceli ekstralar** — Büyük Kafa modu ve daha fazlası.
- Katalogda yüksek çözünürlüklü NPC portreleri.

### Silah

Oyunun tüm kataloğunu kapsayan, 14 kategoriye ayrılmış eksiksiz bir silah yönetim sistemi:

| Kategori | Kategori |
|---|---|
| Tabancalar | Revolverler |
| Hafif makineli tüfekler | Av tüfekleri |
| Taarruz tüfekleri | Taktik tüfekler |
| Keskin nişancı tüfekleri | Makineli tüfekler |
| Fırlatıcılar | Patlayıcılar |
| Özel | Yakın dövüş |
| Spor | Ekipman |

- Oyundaki gerçek silah adları.
- Kataloğun çoğu için yüksek çözünürlüklü silah resimleri.
- Mevcut bir silahı değiştirirken çakışmaları önlemek için yeni silah verilmeden önce silah yuvaları temizlenir.
- Mühimmat seçenekleri.
- **Tek vuruşta öldürme** — vurduğunuz her şey anında ölür: hasar her can havuzunun ötesine itilir, daha ılımlı hasar çarpanının yanında.
- Silah hasarı seçenekleri.
- **Tümünü ver / Tümünü doldur / Tümünü kaldır** — toplu cephanelik eylemleri: tüm katalog aşamalı olarak verilir, taşıdığınız her şeyin cephanesi doldurulur veya envanter tek tuşla boşaltılır.

### Araç

#### Araç oluşturma

- Arabalar
- Motosikletler ve bisikletler
- Tekneler
- Hava araçları
- Kamyonlar, minibüsler ve hizmet araçları
- Acil durum araçları
- Askerî araçlar

Araçlar, desteklenen arabalar, bisikletler ve motosikletler için oyuncunun yaklaşık 4 metre önünde, yerde oluşur. Diğer araç türleri kendi yerel oluşma davranışını korur.

- **Performans değerleri** — araç önizlemesinin altında 10 üzerinden Hız / İvme / Yol tutuş / Fren değerleri (toplulukça ayarlanmış [Palmshift](https://github.com/Piixell/Palmshift) verilerinden) — yalnızca verinin kapsadığı araçlar için gösterilir; bilinmeyen bir değer kendi satırını dışarıda bırakır.
- **Special & Standout** — beş kategoride 282 hikaye, çete, görev ve benzersiz özel yapı: araç özel kiti, parçaları ve kaplaması takılı olarak belirir.

#### Araç modları

Aracınız için her şey tek bir alt menüde:

- **Yıkılmaz araç** — hepsi bir arada koruma: etkinken araç sürekli onarılır (kaporta, parçalar), temizlenir (kir, çıkartmalar, ıslaklık), motor/gövde/benzin sağlığı tam tutulur ve her saniye yeniden yenilmez olarak işaretlenir — gerçekten fabrika çıkışı gibi kalır ve açtıktan *sonra* bindiğiniz araca bile uygulanır.
- **Takip cihazını kaldır** — içinde veya yanında bulunduğunuz arabadan hırsızlık önleme takip cihazını söker: arabayı tutmak veya satmak size kalmış.
- **Azami hızı aç** — basit bir AÇIK/KAPALI: açıkken aracın azami hız sınırını on katına çıkarır — fiilen sınırsız — sürekli uygulanır, yani her yeni araca sizi takip eder; kapalıyken oyunun kendi sınırını tek seferde geri yükler.
- **Hız artışı** — gerçek seçenekli ivme çarpanı: Kapalı / x1.5 / x2 / x3 / x5, azami hız sınırından bağımsız. Dilediğiniz gibi birleştirin: etkili ama sınırlı veya roket gibi.
- **Nitro, Emniyet kemeri, Sınırsız yakıt, Lastikler asla patlamaz**.
- **Drift lastikleri ve Drift seviyesi** — ayarlanabilir şiddette, destekleyen araçlar için arcade drift sürüşü.
- **En yakın aracı getir** — 60 m içindeki en yakın araç, tekerlekleri üzerinde, önünüze taşınır.
- **Kapıları aç/kapat** — herhangi bir kapı açıksa hepsi kapanır, aksi halde hepsi açılır — kaput ve bagaj da dahil.
- **Kapıları sök** — tüm kapılar tek basışla sökülür.
- **Fren gücü** — frenler daha sert ısırır: Stok / x2 / x3 / Anında, yavaşlama kare kare uygulanır.
- **Ağırlıksız, Çarpışma yok, Opaklık, Direksiyon sapması** — fizik toggle'ları: süzülen, hayalet, şeffaf ya da bir yana çeken bir araba.
- **Spawn sonrası içine bin** — araç belirdikten sonra doğrudan sürücü koltuğuna oturursunuz.
- **Son aracı çağır** — son sürdüğünüz araç tekerleklerinin üzerine oturarak önünüze ışınlanır. **En yakın araca bin** — 100 m içindeki en yakın aracın sürücü koltuğuna doğrudan. **Kir seviyesi & Kapıları kilitle** — bakım kontrolleri: arabanın ne kadar kirli göründüğü ve kapılarının kilitli kalıp kalmadığı.

### Işınlanma

Kategoriye göre düzenlenmiş, pakete dahil koordinat listeleri:

- Şehirler
- Koleksiyon kartları
- WAiNK tarama noktaları
- Benzersiz araçlar
- Vice City dükkânları
- Paskalya yumurtaları

Ek seçenekler:

- **10 kayıtlı konum yuvası** — kendi noktalarınızı kaydedin, yeniden yükleyin ve yeniden adlandırın.
- **Son ışınlanmayı geri al** — her ışınlanma nerede olduğunuzu hatırlar; tek basış sizi geri götürür.
- Haritadaki işaretli noktaya ışınlanma.
- Görev hedefine ışınlanma.
- İleri fırlama.
- Oturumlar arasında saklanan koleksiyon ilerlemesi takibi.

### Dünya

- **ESP** — yaya ve araçları duvarların ardından, çeşitli modlar ve menzillerle görün.
- **Bölgeyi temizle** — çevrenizdeki trafiği, yayaları veya her şeyi kaldırın.
- Günün saati ve dünya hızı.
- Hava durumu kontrolü.
- **Menü açıkken ağır çekim** — silah tekerleği tarzı: siz gezinirken dünya yarı ya da çeyrek hızda akar ya da durur (Kapalı / Yarı / Çeyrek / Duraklatılmış).
- **Eksiksiz hava durumu** — oyunun sahip olduğu 166 hava tipinin tamamı: 33 ana tip artı klasik liste, dört mevsim varyantları ve görev havaları; her biri oyunun tuttuğu şekilde zorlanır (bir dakika sonra kaybolmaz). **Yağmur, rüzgar ve kar tipten bağımsız kontrol edilir** — sıfırdan şiddetliye altı yağmur seviyesi, altı rüzgar hızı, tipiye kadar beş kar seviyesi — artı isteğe bağlı **yıldırım**, **Bu havayı tut** (kendi gökyüzünü dayatan bir görev geri itilir), tam **dondurma** ve döngüyü oyuna geri veren **normale dön**.
- **Dünya hızı x2'ye kadar ya da tam duraklatma** — dünyanın zamanı, kaplumbağadan iki katına, ya da tamamen durmuş.
- Trafiği ve yayaları devre dışı bırakma.
- **Trafik ve yaya yoğunlukları, kaydırıcılarla** — boş sokaklardan kalabalığın iki katına, yedi adımda (Yok / x0.25 / x0.5 / x0.75 / Normal / x1.5 / x2), sadece açık kapalı yerine.
- **Trafiği dondur / yayaları dondur** — çevrenizdeki her araç (ya da yaya) olduğu yere sabitlenir; kendi aracınız, yolcuları ve korumalarınız asla donmaz, kapalı her şeyi serbest bırakır.
- **Ayarlanabilir yerçekimi** — Normal, Düşük, Çok düşük ya da Yok, her şey için (ay yerçekimi kendi hazır ayarı olarak kalır).
- **Deniz seviyesi** — okyanusun kendisi dokuz adımda yükseltilip alçaltılır, karadan -50 m altına ya da şehrin +120 m üstüne, kapatınca aynen geri yüklenir.
- Ay yerçekimi.
- Haritayı aç.
- Ek dünya seçenekleri.

### Mod Atölyesi

`Araç → Mod Atölyesi` altında — Kerosene araştırmasının portu, oyunun kendi mod bileşeni üzerinden (her iç çağrı build 1.0.2.1'e karşı bayt bayt doğrulanmış ve istisna korumalı; yanlış bir build tahmin etmek yerine atölyeyi kapalı tutar).

- **Aracın sahip olduğu her slot, oyunun listelediği her parça** — motor, fren, şanzıman, süspansiyon, gövde, jantlar, farlar, plakalar, polis donanımı ve dahası, her parça gerçek adıyla (oyun dosyalarından adlandırılmış 23.298 parça), atölyenin yaptığı gibi sol/sağ ile **canlı** takılır: oradaki çıkar, yenisi takılır ve uyum bir an sonra doğrulanır — fitting native'inin reddettiği parça oyunun kendi ekleme rutiniyle bir kez daha denenir, böylece başka kitlerin parçaları da uyar.
- **Tam yükseltme** — her performans slotundaki en yüksek Stage ya da Level, tek basışta. Görünüm aynı kalır.
- **Stoka dönüş** — atölyenin araçta değiştirdiği her şey tam olarak eski haline döner.
- **Canlı RGB özel boya** — ana ve ikincil renkler kırmızı/yeşil/mavi kaydırıcılarla, her değişiklik oyunun ~4.000 boyasından en yakınına anında eşlenip uygulanır; **Geri yükle** aracın atölyeye ilk değdiği andaki boyasını geri getirir.

- **Fabrika Sürümleri** — polis, taksi, sahil güvenlik, askeri, lifeguard ve özel sürümler: oyun bunları presetlerden kurar (polis Lowline, düz modelin polis kiti üzerinde halidir) ve atölye bunları içinde olduğunuz arabaya uygular — 327 modelde 3.344 fabrika preseti, servis olanları adıyla. Nadiren arabayı gövdesiz bırakacak bir preset izlenir ve gövde geri takılır.
- **Bu Aracın Parçaları** — modelin diğer sürümlerinin taşıdığı her parça (ışık barları, itme barları, servis kaplamaları…) slotun listesine otomatik katılır, herhangi bir parça gibi takılır.

### Spooner

Ana menüden — Kyuhl'un nesne yaratımının portu (Kerosene'in Spooner araştırması), oyunun kendi async yaratım görevleri üzerinden, tam olarak pedlerin ve araçların burada zaten yaratıldığı gibi:

- **Adlarıyla 4.760 nesne**, bu build'de çalışan bir oyundan okunan 19 kategoride (mobilya, kasa, yol çalışması, ışık, tabela, yiyecek, alet…), her biri geçerli model olarak doğrulanmış. Bir basış ve nesne baktığınız yere, yere düşer.
- **Yerleştirdiğinizi ayarlayın** — son nesne basış başına çeyrek metre dünya eksenlerinde kayar, on beş derece döner, yerinde donar (artık hiçbir şey kıpırdatamaz, içinden geçseniz bile), silinir; **Hepsini sil** spooner'ın yerleştirdiği her şeyi bir anda kaldırır.

Onların spooner'ı serbest kamera uçurur ve fareyle sürükler; bu, menünün kendi yolu — nesneler aynı, aynı yaratım görevleriyle yapılır, aynı şekilde gösterilir ve tutulur.

### Kum Havuzu

`Eğlence → Kum Havuzu` altında — fizik oyuncakları, tek bir çekirdek üstünde: çevrenizdeki yaya ve araçlar oyunun kendi havuzlarından taranır ve oyunun kendi itişiyle itilir (kütleyle orantılı — aynı sayı bir insanı da bir kamyonu da oynatır).

- **Şok dalgası** — tek basış 15 m içindeki her şeyi sizden uzağa fırlatır.
- **Kuvvet alanı** — aynı itiş, saniyede birkaç kez, 6 m içine giren her şeye.
- **Deprem** — on saniye: kamera sarsılır, araçlar zıplar ve kayar, insanlar sallanır.
- **Yerçekimi çevirici** — çevrenizdeki her şey yerçekimini kaybedip yükselir; kapalı geri verir.
- **Düşük yerçekimli arabalar** — araçlar yerçekimlerinin çeyreğini aşağı itiş olarak tutar: tümseklerde uçmak yerine süzülürler.
- **Meteor yağmuru** — çevrenizde rastgele noktalarda patlamalar, asla on iki metreden yakın değil.
- **Zincirleme patlamalar** — enkaz bir araç yanındakileri patlatır.
- **Eğlence silahı** — vurduğunuz şey, seçiminiz: olduğu yere sabitlenir (bırakmak için tekrar vurun), birkaç saniye havalanır, devrilir (insanlar sonra kalkar) — ya da silinir, geri alınmaz.
- **Telekinezi** — baktığınız şey önünüzde süzülür ve nişanınızı izler; bir satır onu baktığınız yöne fırlatır.
- **Kasırga** — bir huni etrafınızda dolaşır: ulaştığı şey döner, yükselir ve fırlatılır.
- **Kara delik** — önünüzdeki bir nokta her şeyi içine çeker; merkeze ulaşan yok olur.
- **Atılım** — baktığınız yöne kısa bir sıçrayış, duvarlardan önce durur.
- **Fırlatma koltuğu** — araçtan çıkıp dümdüz yukarı.
- **Ateş izi** — hareket ettikçe arkanızda ateşler.
- **Tutuşturma dokunuşu** — sürtündüğünüz insanlar alev alır.
- **Money Gun**: mermilerinizin düştüğü yere para düşer — toplandığında ödeyen ganimet propları. **Yere çarpma**: havada yürüyerek, dümdüz aşağı hızla, inişin etrafındaki her şey savrulur, düşme hasarı yok.
- **Sapan**: vurduğunuz şey baktığınız yöne fırlatılır. **Işınlanma**: bir atış sizi değdiği şeye götürür, saniyede bir.
- **Araba / yaya yağmuru**: etrafınızda gökten araçlar ve insanlar düşer — her biri otuz tutulur. **Zombi modu**: etraftakilerin yarısı dönüşür, sadece yumruk. **Vehicle gun**: her atış baktığınız yöne bir araç fırlatır. **Stuntlar**: ileri atılım, büyük ve yan sıçrama — Menyoo'nun kick'leri.

Oyuncaklar yeniden başlatmada kendiliğinden açılmaz (yalnızca seçilen silah modu hatırlanır) — diğer menülerde olduğu gibi yıkıcı olanlar her oturumda isteğe bağlıdır.

### Emotes & Fortnite HUD

`Fun → Emote Wheel & Fortnite HUD` altında — [VI-Emotes](https://github.com/skicarver522/VI-Emotes)'ten taşınmış, yerel bir iskelet poz motoruyla çalışan eksiksiz bir emote paketi:

- **Emote Wheel** — radyal bir tekerlek (kumandada RB + B, klavyede Z): 115 temel emote gömülü, kutudan çıkar çıkmaz hazır.
- **Emotes Locker** — tarayıcı: her emote önizlemesiyle, favoriler bir tık ötede.
- **Party Mode** — yakındaki NPC'ler sizinle senkron dans eder; yarıçap ve kişi sayısı sizin seçiminiz.
- **Emote müziği** — her emote'un kendi parçası, intro ve döngü.
- **Fortnite HUD** — her zaman F7 ile açılıp kapatılabilen kaplama çubuğu.
- **Full Emotes Pack** — menü içi isteğe bağlı bir indirme, gömülü olanlara topluluk paketini (1.391 emote) ekler.

### Overlay panelleri

`Ayarlar → Overlay` altında bulunur:

| Panel | Açıklama |
|---|---|
| **FPS** | Oyundaki gerçek kare hızı; kare üretimi etkinken kare üretim hızı da. |
| **CptnTrainer Ayrıntıları** | İşlemci, GPU ve RAM kullanımı, GPU 3D yükü ve VRAM, konsol ve sürüm bilgisi, upscaler, kare üretimi ve ışın izleme durumu, pencere çözünürlüğü ve panel performans maliyeti. |
| **Hız göstergesi** | Sürüş sırasında duyarlı bir hız çubuğu. |
| **Günlükler** | Etkinken `CptnTrainer.log` dosyasını yazar. |
| **Ekran görüntüsünü kaydet** | Bir sonraki kareyi trainer menüsü olmadan PNG olarak yakalar. |

Ayrıntılar paneli içeriğine göre otomatik olarak ayarlanır ve her zaman ana menünün altında çizilir.

Trainer menüsü ve overlay panelleri, desteklenen ekran yakalama yöntemlerinin dışında tutulur.

### Injector

Sade ve dürüst bir injector:

- Tek dosya: trainer `CptnTrainer-Injector.exe` içine gömülüdür (yaklaşık 110 MB); kopyalanacak, taşınacak ya da birlikte tutulacak başka bir şey yoktur.
- Exe'nin yanında bırakılan bir `CptnTrainer.dll`, gömülü trainer yerine kullanılır (bir derlemeyi denemek için kullanışlıdır); log hangisinin yüklendiğini tam olarak söyler, bu yüzden eski bir kopya fark edilmeden kalmaz. Gömülü trainer'a dönmek için silin.
- `↑ / ↓` ile çalışan oyun işlemini seçin, enjekte etmek için `Enter` tuşuna basın.
- Yalnızca görünür uygulama pencereleri listelenir; sistem ve arka plan işlemleri dışarıda bırakılır.
- Çift enjeksiyon koruması — aynı işleme iki kez veya trainer'ı zaten çalıştıran bir işlem varken ikinci bir işleme enjekte etmeyi reddeder.
- Bir şey ters gittiğinde günlüğe hassas hata kodları (`INJ-01` ile `INJ-11` arası) yazılır.
- Yerleşik günlük görüntüleyici: `CptnTrainer-Injector.exe logs`.
- FoxHound ve Darner dahil farklı oyun portlarını ve yükleyicilerini destekler.
- Oyunu yeniden başlatmadan enjeksiyonu geri alma ve yeniden enjekte etme desteği — kapatma sırası sağlamlaştırılmıştır: çalışan iş parçacıkları düzgünce birleştirilir, kancalar geri yüklenir ve DLL, çalışan kodun altından boşaltılmaktansa yüklü ama etkisiz kalmayı tercih eder.

---

## Durum

> [!WARNING]
> Bu proje devam eden bir çalışmadır. Bazı özellikler deneyseldir ve oyun sürümleri arasında değişebilir.

- **[WIP]** ile işaretli özellikler, oyunun iç yapısına dair varsayımlara dayanır. Hiçbir etkileri olmayabilir veya nadir durumlarda oyunun çökmesine neden olabilirler.
- Çökmelere yol açtığı bilinen özellikler gri gösterilir, ancak beklenmedik sorunlar yine de yaşanabilir.
- Oyun, enjekte edilmiş bir trainer için gereken bilgiyi sunmadığında (örneğin sahne/çıktı çözünürlüğü veya canlı GPU sayaçları) bazı paneller `-` gösterebilir.
- Oyun güncellemeleri mevcut özellikleri bozabilir veya uyumluluk düzeltmeleri gerektirebilir.
- **DualSens Controller** arka ucu yeni yayınlandı — PlayStation kumandanız bu modda sessiz kalıyorsa lütfen bildirin (aşağıya bakın), her şeyden çok yardımı dokunur.

---

## Katkıda Bulunanlar

CptnTrainer şunların çalışmalarına dayanır:

- **[SPIN0ZAi](https://github.com/SPIN0ZAi)** — Special & Standout araçlar, toplu cephanelik eylemleri, araç çağırma ve bakım kontrolleri ve tüm emote paketi: tekerlek, locker, party mode ve Fortnite HUD.
- **[VI-Emotes](https://github.com/skicarver522/VI-Emotes)** — emote paketinin taşındığı emote motoru ve poz formatı (MIT).
- **[Kerosene](https://github.com/ACDevkit/Kerosene)** — mod atölyesi araştırması ve Spooner'ın taşındığı nesne oluşturma.
- **[Save Garage](https://github.com/NotHGM/save-garage) & [Astra XO](https://github.com/jazzbuzz/astraxo-gta6-save-editor)** — doğrulanmış özel araç preset verileri (GPL-3.0).
- **[Palmshift](https://github.com/Piixell/Palmshift)** — toplulukça ayarlanmış araç performans dereceleri.

## Geri bildirim

Bir şey çöküyor, yanlış çalışıyor veya hatalı görünüyorsa lütfen şunları anlatan bir [issue açın](../../issues):

- O sırada ne yapıyordunuz.
- Hangi özelliği kullanıyordunuz.
- Ne olmasını bekliyordunuz.
- Gerçekte ne oldu.

### Günlükler

Günlük dosyanızı eklemek büyük ölçüde yardımcı olur.

Önce günlük kaydını şuradan etkinleştirin:

`Ana menü → Ayarlar → Diğer → Günlükler`

Ardından şu dosyayı issue'nuza ekleyin:

```text
%LOCALAPPDATA%\victory\CptnTrainer\CptnTrainer.log
```
- Oyun işlemini seçme ve enjekte etme.
- Trainer'ı geri alma ve yeniden enjekte etme.

Geri bildirimler ve hata raporları, CptnTrainer'ın ve gelecekteki oyun sürümleriyle uyumluluğunun gelişmesine yardımcı olur.
