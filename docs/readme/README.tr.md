# FileNavigation

[Tüm diller](../../README.md) · [En son sürüm](https://github.com/CSXFanMeng/filenavigation/releases/latest)

FileNavigation, seçilen yerel dizindeki dosya ve klasörleri bulmak için Rust + Tauri ile geliştirilmiş bir masaüstü uygulamasıdır. Arama tamamen yerel bilgisayarda çalışır; adlar, yollar veya içerik yüklenmez.

## Özellikler

- Kaynak kodları, çağrı yığınları ve ayarlarda görüntüleyici içeren yerel dönen INFO/WARN/ERROR günlükleri ([DIAGNOSTICS.md](../DIAGNOSTICS.md))
- Ayrıntılı program bilgileriyle dosya kullanımı denetimi ve onaylı, kimliği doğrulanmış serbest bırakma
- Yerel dosya ve klasör arama
- Yerel bir klasörü pencereye sürükleyerek geçerli arama kurallarıyla hemen arayın
- Tek dosyalar, tüm klasörler ve filtrelenmiş sonuçlar için karşılaştırılabilir genel parmak izli yerel SHA-256/SHA-512 bütünlük doğrulaması
- Klasörlerde, geçerli arama klasöründe veya filtrelenmiş sonuçlarda SHA-256 doğrulamalı, grup başına bir korumalı kopyalı ve çöp kutusundan kurtarılabilir yinelenen dosya temizliği
- Büyük/küçük harf denetimli düz metin veya düzenli ifade dosya adı eşleştirmesi
- İptal ve canlı ilerleme destekli tamamen asenkron Rust/Tauri arka ucu
- Sonuç filtreleme, tür filtresi, sıralama ve aşamalı işleme
- Varsayılan olarak katlanmış klasörler, klasör öncelikli sıralama ve toplam boyutlarla göreli çok düzeyli sonuç ağacı
- Anahtar sözcük veya sonuç sınırı olmadan tüm görünür öğelere göz atma
- Lucide simgeleri ve erişilebilir odak durumlarıyla modern duyarlı arayüz
- Uygulamanın çizdiği kenarlık ve yerelleştirilmiş denetimlerle çerçevesiz pencere
- Sabit çalışma alanı ve bağımsız kayan sonuç listesi
- Ayrı dil dosyalarıyla 20 dil arayüzü
- Başlık çubuğu güncelleme penceresinde kaydırılabilir yerelleştirilmiş GitHub notları ve imzalı otomatik kurulum
- Kalıcı açık ve koyu temalar sunan ayarlar penceresi
- Bütünlük doğrulaması için yükleyici özetleri

## İndirmeler

- Windows: `.exe` ve `.msi`
- macOS: `.dmg` ve `.app`
- Linux: `.deb`, `.rpm` ve `.AppImage`

[GitHub Releases](https://github.com/CSXFanMeng/filenavigation/releases/latest) sayfasından indirin.

## Geliştirme Ve Derleme

```bash
npm install
npm run tauri:dev
npm run tauri:build
```

PowerShell `npm.ps1` dosyasını engellerse `npm.cmd` kullanın. Çıktılar `src-tauri/target/release/bundle/` altındadır.

## Diller Ve Güncellemeler

Çeviriler `src/i18n/locales` altında tutulur. [RELEASE_NOTES.md](../../RELEASE_NOTES.md), `<!-- lang:xx -->` bloklarını kullanır. Güncelleme denetimi geçerli dili, ardından İngilizceyi ve son olarak tam Release metnini seçer.

## OpenAI Codex Ve GPT-5.6 İle Geliştirildi

OpenAI Codex ve GPT-5.6; mimari, iptal edilebilir eşzamansız arama, modüler uluslararasılaştırma, duyarlı ve çerçevesiz arayüz hata ayıklama, platformlar arası CI ve sürüm otomasyonu, çok dilli belgeler ve sürekli derleme ile test doğrulaması için mühendislik iş birliği araçları olarak kullanıldı.

Yapay zeka yalnızca geliştirme sırasında kullanılır. FileNavigation çalışma zamanında OpenAI hizmetlerini çağırmaz ve dosya adlarını, yolları, aramaları veya dosya içeriklerini herhangi bir modele göndermez.

## Lisans

Proje [FileNavigation Non-Commercial Source License](../../LICENSE.md) kullanır. Ticari kullanım, yeniden satış, SaaS barındırma, ücretli hizmetler, kapalı ticari entegrasyon ve ticari ürünlerde paketleme yasaktır.
