<div align="center">

# CptnTrainer

**Windows için bağımsız oyun içi eğitmen (trainer).**

Eğitmen DLL'ini oyuna enjekte edin, klavyede `F4` veya `INSERT`, kontrolcüde `RB + A` tuşlarına basarak oyun içindeki tam menüyü açın.

![Platform](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Stars](https://img.shields.io/github/stars/CptnMathh/CptnTrainer?style=flat-square)
![Issues](https://img.shields.io/github/issues/CptnMathh/CptnTrainer?style=flat-square)

[🇬🇧 English](README.md) | **🇹🇷 Türkçe**

Proje işinize yarıyorsa depoya yıldız vermeyi düşünebilirsiniz. Desteğiniz geliştirmeyi sürdürmemize yardımcı olur.

Discord: [Topluluğa katılın](https://discord.gg/3skm5dxXZq)

**[▶ Etkileşimli çevrimiçi demoyu görüntüleyin](https://cptnmathh.github.io/CptnTrainer/)**

</div>

# Proje açık kaynak — birlikte geliştirelim!

> [!WARNING]
> Katkı ve birleştirme isteklerinde lütfen performansı, çökme güvenliğini ve farklı oyun sürümleriyle uyumluluğu gözetin. Menü düzenini koruyun: en yararlı seçenekler üstte olmalı. Geliştirme aşamasındaki özellikleri `[WIP]` etiketiyle işaretleyin ve tüm dillerdeki çevirileri güncelleyin. Değişikliklerinizi ve çalışma şeklini açıkça anlatın.

## İçindekiler

- [Genel Bakış](#genel-bakış)
- [Kullanım](#kullanım)
- [Kontrolcü Desteği](#kontrolcü-desteği)
- [Özellikler](#özellikler)
- [Durum](#durum)
- [Geri Bildirim](#geri-bildirim)

---

## Genel Bakış

CptnTrainer, çalışan bir `.exe` işlemine trainer DLL'i yükleyen ve oyun içinde tam özellikli bir menü açan bağımsız bir enjektördür.

- Oyun dosyalarını değiştirmeniz gerekmez.
- Oyun klasörüne müdahale edilmez.
- Geleneksel bir kurulum gerekmez.
- Ayarlar, kayıtlı konumlar ve günlükler ayrı bir yerde saklanır.
- Menü dilleri: **İngilizce, Fransızca, İspanyolca, Türkçe, Basitleştirilmiş Çince ve Geleneksel Çince**. Çevrilmemiş veya sonradan eklenen metinler İngilizce kaynak metniyle gösterilir.

## Kullanım

1. `CptnTrainer-Injector.exe` ve `CptnTrainer.dll` dosyalarını aynı klasöre koyun. Bu klasör herhangi bir yerde olabilir; iki dosyanın birlikte durması yeterlidir.
2. `CptnTrainer-Injector.exe` dosyasını çalıştırın.
3. Ok tuşlarıyla çalışan oyun işlemini seçin.
4. DLL'i enjekte etmek için `Enter` tuşuna basın.
5. Oyun içi menüyü açın:

| Aygıt | Kısayol |
|---|---|
| Klavye | `F4` veya `Insert` |
| Oyun kumandası | `RB + A` |

> [!NOTE]
> Eğitmenin oluşturduğu ayarlar, kayıtlı konumlar ve günlükler şu klasörde tutulur:
>
> `%LOCALAPPDATA%\victory\CptnTrainer\`
>
> Ayarlar `CptnTrainer-Setting.toml` dosyasındadır. Bu dosya elle düzenlenebilir TOML biçimindedir. Kayıt işlemleri atomiktir; bozuk dosyalar yedeklenir ve eski sürümlerdeki `key=value` dosyaları ilk açılışta otomatik olarak taşınır.

## Kontrolcü Desteği

**Otomatik** mod varsayılandır: ilk algılanan giriş türü kullanılır. Xbox kumandaları ve XInput emülasyonu yapan cihazlar (Steam Input, DS4Windows) XInput kullanır. XInput tarafından görülmeyen PlayStation DualSense, DualShock 4 ve Switch Pro kumandaları ilk girişte algılanır; seçilen arka uç sonraki oturumlarda da hatırlanır.

`Settings → Pad input` bölümünden arka ucu yeniden enjeksiyon yapmadan değiştirebilirsiniz:

| Seçenek | Açıklama |
|---|---|
| **Automatic** | Kumandayı otomatik algılar. |
| **DualSens Controller** | XInput ve Windows.Gaming.Input arka uçlarını birlikte kullanır. |
| **Xbox Controller** | Yalnızca XInput kullanır. |

Menüde gezinme, açma/kapatma, favorilere ekleme ve kaydırma işlemleri kumandayla yapılabilir. Enjeksiyondan sonra kumanda takmak da desteklenir.

## Özellikler

### Menü

Sık kullanılan özelliklere öncelik veren menü düzeni:

**Favoriler → Oyuncu → Araç → NPC → Silah → Işınlanma → Dünya → Hava Durumu ve Saat → Eğlence → Diğer → Ayarlar**

- **Klavye:** Ok tuşları, Enter, Backspace ve Delete.
- **Oyun kumandası:** D-pad, A/B, favoriler için Y ve menüyü açıp kapatmak için RB + A.
- **Fare:** Üzerine gelme, tıklama, tekerlekle kaydırma ve kaydırma çubukları.
- **Arama:** `Ctrl+F` ile hileleri, araçları, silahları ve konumları arayın.
- **Favoriler:** `F3`, `F`, kumandadaki `Y` veya orta fare tuşuyla satırları favorilere ekleyin.
- **Üç görünüm:** Klasik liste, kumanda odaklı simge şeridi ve PC paneli.
- **Kişiselleştirme:** Renk temaları, menü boyutu, satır yoğunluğu, opaklık, başlık görseli ve geçiş stili.
- **Yüksek çözünürlüklü görseller:** Araçlar, silahlar, NPC portreleri ve hayvanlar.

### Oyuncu

- **God Mode:** Oyuncunun hasar almasını engeller.
- **Can ve Zırh:** Sağlık ve zırhı yeniler.
- **Görünmezlik:** Oyuncu modelini gizler ve NPC tepkilerini engeller.
- **Sessiz Mod:** NPC'lerin oyuncuyu yok saymasını sağlar.
- **Ragdoll Yok:** Sersemleme ve ragdoll etkilerini engeller.
- **Sınırsız Dayanıklılık** ve **Aranma Seviyesi** kontrolleri.
- **Karakter Özellikleri:** Lucia ve Jason için can, dayanıklılık ve odak değerleri.
- **Noclip:** Klavye veya kumandayla dünyada serbestçe hareket edin.

#### Vücut Şekli

Jason ve Lucia için ayrı ayrı düzenlenebilen vücut editörü:

- Göğüs, karın ve bel, kalça, bacaklar, kollar ve omuzlar, sırt ve boyun dahil altı kategoride 36 ayrı kontrol.
- Vücut yağı ve kası için toplu ayar kaydırıcıları.
- `-100%` ile `+150%` arasında, yüzde 5'lik adımlarla canlı düzenleme.
- Ayarlar karakter başına oturumlar arasında saklanır.
- Tek tuşla her iki karakterin vücut ayarlarını sıfırlama.

#### Para Yönetimi

- **Nakit bakiyesi:** Hedef değeri girin ve Enter ile oyunun yerel ödül sistemi üzerinden eşitleyin.
- **Banka bakiyesi:** En fazla **999.999.999 $**. Birden fazla para yığını desteklenir.

### NPC

- **NPC olarak oyna:** Lucia ve Jason dahil katalogdaki karakterleri kontrol edin.
- **NPC oluştur:** Katalogdan dünyaya karakter ekleyin.
- **Vücut değiştirme:** Eski karaktere dönüldüğünde NPC normal yayaya dönüşür.
- **Vücut değişimini kaydet:** İsteğe bağlı olarak sonraki oturumda geri yükleyin.
- **Koruma görevlileri:** Koruma oluşturun, yönetin ve kaldırın.
- Büyük Kafa modu ve diğer eğlenceli seçenekler.

### Silah

Oyundaki silah kataloğunu 14 kategoride yönetin: tabancalar, revolverler, hafif makineli tüfekler, pompalı tüfekler, taarruz tüfekleri, taktik tüfekler, keskin nişancı tüfekleri, makineli tüfekler, roketatarlar, patlayıcılar, özel silahlar, yakın dövüş, spor ve ekipman.

- Oyun içindeki gerçek silah adları ve çoğu silah için yüksek çözünürlüklü görseller.
- Mühimmat ve silah hasarı seçenekleri.
- Yeni silah verilmeden önce çakışmaları önlemek için silah yuvaları temizlenir.

### Araç

**Araç oluşturma:** Arabalar, motosikletler, bisikletler, tekneler, hava araçları, kamyonetler, ticari ve acil durum araçları ile askeri araçlar.

**Araç modifikasyonları:**

- Aracı hasara karşı koruma, otomatik tamir ve temizleme.
- Takip cihazını kaldırma.
- Azami hız sınırını açma ve hız takviyesi.
- Nitro, emniyet kemeri, sınırsız yakıt ve patlamayan lastikler.
- Drift lastikleri ve drift seviyesi.
- Yakındaki aracı oyuncunun önüne getirme.
- Kapıları, kaputu ve bagajı açma/kapatma.

### Işınlanma

Kategoriye ayrılmış hazır konumlar:

- Şehirler
- Koleksiyon kartları
- WAiNK tarama noktaları
- Özel araçlar
- Vice City mağazaları
- Paskalya yumurtaları

Ek seçenekler: 10 kayıtlı konum yuvası, harita işaretçisine ışınlanma, görev hedefine ışınlanma, ileri atlama ve oturumlar arasında saklanan koleksiyon ilerlemesi.

### Dünya ve Hava Durumu

- **ESP:** Yayaları ve araçları duvarların arkasından görme.
- **Bölgeyi temizle:** Trafiği, yayaları veya çevredeki her şeyi kaldırma.
- Günün saati, dünya hızı ve hava durumu kontrolü.
- Trafiği ve yayaları devre dışı bırakma.
- Ay yerçekimi, haritayı açığa çıkarma ve ek dünya seçenekleri.

### Ekran Üstü Paneller

`Settings → Overlay` bölümünde bulunur:

| Panel | Açıklama |
|---|---|
| FPS | Oyunun gerçek kare hızı ve etkinse kare oluşturma hızı. |
| CptnTrainer Details | CPU, GPU, RAM, VRAM, çözünürlük ve performans bilgileri. |
| Speedometer | Araç kullanırken hız göstergesi. |
| Logs | Etkinleştirildiğinde `CptnTrainer.log` dosyasına kayıt yazar. |
| Save Screenshot | Eğitmen menüsü olmadan sonraki kareyi PNG olarak kaydeder. |

### Enjektör

- Yaklaşık 350 KB boyutunda, içine DLL gömülmemiş enjektör.
- DLL'i kendi klasöründen okur; iki dosyayı birlikte istediğiniz yere taşıyabilirsiniz.
- Çalışan oyun işlemini ok tuşlarıyla seçip Enter ile enjekte edin.
- Yalnızca görünür uygulama pencereleri listelenir.
- Aynı işleme iki kez enjeksiyon yapılmasını engeller.
- Hatalar `INJ-01`–`INJ-11` kodlarıyla kaydedilir.
- Yerleşik günlük görüntüleyici: `CptnTrainer-Injector.exe logs`.
- FoxHound ve Darner dahil farklı oyun portları ve yükleyiciler desteklenir.
- Oyunu yeniden başlatmadan DLL'i çıkarma ve yeniden enjekte etme desteği.

## Durum

> [!WARNING]
> Bu proje geliştirme aşamasındadır. Bazı özellikler deneyseldir ve oyun sürümleri arasında değişebilir.

- `[WIP]` etiketli özellikler oyunun iç işleyişiyle ilgili varsayımlara dayanır; etkisiz kalabilir veya nadiren oyunun çökmesine neden olabilir.
- Çökme yaptığı bilinen özellikler devre dışı bırakılır; yine de beklenmedik sorunlar yaşanabilir.
- Oyun güncellemeleri mevcut özellikleri bozabilir veya uyumluluk düzeltmeleri gerektirebilir.

## Geri Bildirim

Bir şey çöker, yanlış çalışır veya hatalı görünürse lütfen [issue açın](../../issues) ve şunları belirtin:

- Ne yapıyordunuz?
- Hangi özelliği kullanıyordunuz?
- Ne olmasını bekliyordunuz?
- Gerçekte ne oldu?

### Günlükler

Günlük kaydını şu menüden etkinleştirin:

`Main Menu → Settings → Other → Logs`

Ardından şu dosyayı issue'ya ekleyin:

`%LOCALAPPDATA%\victory\CptnTrainer\CptnTrainer.log`

Geri bildirimleriniz CptnTrainer'ın geliştirilmesine ve gelecek oyun sürümleriyle uyumluluğuna katkı sağlar.
