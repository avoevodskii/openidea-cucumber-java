# Cucumber Java

OpenIDEA için Java test otomasyonu eklentisi: `.feature` dosyalarında adım tamamlama, hover dokümantasyonu, Scenario Outline / veri tablosu denetimleri, Java adım tanımı üretme, biçimlendirme, proje adım indeksi ve Maven/Gradle üzerinden senaryo çalıştırma. MIT; bkz. `LICENSE`.

- **Kimlik:** `hakanngul.cucumber-java`
- **Plugin API:** `^1.24` (OpenIDEA **v0.1.61+**)
- **Kategoriler:** `frameworks`, `tools`
- **Depo:** <https://github.com/hakanngul/openidea-cucumber-java> *(yayınlanınca)*

## Gereksinimler

- OpenIDEA v0.1.61 veya üstü (plugin API 1.24).
- Çalıştırma özellikleri için proje kökünde Maven (`pom.xml`) veya Gradle (`build.gradle` / `build.gradle.kts`) ve `PATH`'te `mvn` / `gradle`.
- Adım tanımı üretme için projede Cucumber-JVM (`io.cucumber.java.en.*`) veya boş bir test klasörü yeterli; ek araç gerekmez.
- Ağ hesabı/token gerekmez; eklenti hiçbir ağ isteği yapmaz.

## Hızlı başlangıç

1. Eklentiyi kurun (aşağıya bakın).
2. Bir Java/Maven veya Gradle projesinde `.feature` dosyası açın.
3. Bir adım satırında (`Given `, `When `, `Then `...) `Ctrl+Space` ile önerileri görün.
4. Tanımsız adımda `Alt+Enter` → **Cucumber Java: Create step definition for '…'**.
5. Sağdaki **Cucumber** panelinden senaryolara gidin; senaryo satırında çıkan çalıştır düğmesiyle çalıştırın.

### Kurulum (yerel manuel test)

Geliştirme sırasında imzasız paket doğrudan kurulabilir; imzalı paketler yalnızca yayıncısı topluluk indeksinde (`market-index.json`) kayıtlıysa kabul edilir.

- **Paket dosyası:** **Settings › Plugins** › dişli menüsü › **Install Plugin from Package File…** → `dist/hakanngul.cucumber-java-0.1.0-unsigned.oiplugin`.
- **Bağlı klasör (geliştirici döngüsü):** `openidea-plugin link .` → Settings › Plugins › onayla; her `openidea-plugin build` sonrası **Reload from Disk**.
- **Marketplace:** yayınlandıktan sonra Settings › Plugins › Available içinden aranır.

### İzinler

| İzin | Tür | Ne için | Verilmezse |
| --- | --- | --- | --- |
| `project.read` | gerekli (düşük risk) | `.feature`/`.java`/`.kt` okuma, proje sembol araması, tanılama yayınlama, konuma gitme | Eklenti çalışmaz |
| `process:mvn` | isteğe bağlı (yüksek risk) | Feature/senaryo için `mvn test` başlatma | Maven ile çalıştırma çalışmaz |
| `process:gradle` | isteğe bağlı (yüksek risk) | Feature/senaryo için `gradle test` başlatma | Gradle ile çalıştırma çalışmaz |

`process:` izinlerini Settings › Plugins › *Cucumber Java* bölümünden sonradan açabilirsiniz. İzin verilmezse düzenleme, tamamlama, hover, tanılama, biçimlendirme ve panel çalışmaya devam eder.

## Özellikler

### Adım tamamlama ve dokümantasyon

- `Given ` / `When ` / `Then ` / `And ` / `But ` / `* ` sonrasında projedeki Java/Kotlin `@Given`, `@When`, `@Then`, `@And`, `@But`, `@Step` tanımlarından canlı şablonlu öneriler (`<string>`, `<int>`, `<float>`, `<word>`, regex grupları için `${1:value}` sekme durakları).
- Projede kullanılan adım metinleri ve `@tag` etiketleri de tamamlanır.
- Adım üzerinde **hover**: eşleşen `@Annotation`, desen, dosya:satır, metot adı ve yakalanan argüman değerleri; birden fazla eşleşmede belirsiz adım notu.

### Denetimler (Problems paneli)

- **Belirsiz adım:** birden fazla tanım eşleşirse hata ve ilgili tanım konumları.
- **Scenario Outline:** Examples tablosu yok; Examples sütunu olmayan `<param>`; kullanılmayan Examples sütunu; Examples satır hücre sayısı uyuşmazlığı.
- Normal senaryoda `<param>` kullanımı.
- Adım veri tablolarında başlıkla uyuşmayan satır hücre sayısı.
- Not: Tanımsız adımlar için uyarı OpenIDEA'nın yerleşik Cucumber desteğinden gelir; eklenti onun yerine hızlı düzeltmeleri ve Java üretimini sağlar.

### Java adım tanımı üretme

- Alt+Enter → **Cucumber Java: Create step definition for '…'** veya birden fazla tanımsız adım varsa **Create N undefined step definitions**.
- Adım metni Cucumber Expression'a çevrilir (`"metin"` → `{string}`, sayılar → `{int}`/`{float}`).
- Feature adına uyan `*Steps.java` dosyası önceliklidir; yoksa en çok tanım içeren dosya seçilir; hiç yoksa `src/test/java/steps/StepDefinitions.java` oluşturulur.
- Mevcut dosyaya metotlar son `}` öncesine eklenir, eksik `io.cucumber.java.en.*` import'ları konur; tüm değişiklik tek geri alınabilir işlemdir.

### Biçimlendirme ve yapı

- **Reformat Code** / kaydetmede biçimlendirme: 2 boşluk girinti, tablo sütun hizalama, tek boş satır, doc string hizası, İngilizce ve Türkçe Gherkin anahtar kelimeleri.
- **Structure** görünümü: Feature, Rule, Scenario/Scenario Outline/Background, Examples.
- Scenario Outline içinde aynı `<param>` ve Examples sütununun vurgulanması.

### Çalıştırma

- TestNG runner örneği: `@CucumberOptions(...) public class RunCucumberTest extends AbstractTestNGCucumberTests {}`. `io.cucumber.testng.AbstractTestNGCucumberTests`, `io.cucumber.testng.CucumberOptions` veya tam nitelikli `@io.cucumber.testng.CucumberOptions` algılanır; TestNG demo projesi: `../saucedemo-cucumber-testng-demo`.
- Feature satırında hem **Run Feature** code lens hem de yeşil **Run Feature** gutter düğmesi; her senaryo satırında **Run Scenario** gutter düğmesi.
- Java/Kotlin Cucumber runner sınıflarında (JUnit 4 `@RunWith(Cucumber.class)`, JUnit Platform `@Suite`/`@IncludeEngines("cucumber")`, TestNG `AbstractTestNGCucumberTests` / `@CucumberOptions`) sınıf satırında **Run Cucumber Tests** code lens ve yeşil gutter düğmesi; tıklayınca Maven `-Dtest=<RunnerFQCN>` / Gradle `--tests <RunnerFQCN>` ile runner sınıfı çalıştırılır.
- Maven: `mvn test -Dcucumber.features=<göreli-yol>[:satır] [-Dtest=<Runner>]`
- Gradle: `gradle test [--tests <Runner>] -Dcucumber.features=<göreli-yol>[:satır]`
- Runner algılama: JUnit 4 (`@RunWith(Cucumber.class)`), JUnit Platform (`@Suite` + `@IncludeEngines("cucumber")` / `io.cucumber.junit.platform.engine`) ve **TestNG** (`extends AbstractTestNGCucumberTests`, `@CucumberOptions` / `io.cucumber.testng.CucumberOptions`).
- Gradle'da `-Dcucumber.features` sistem özelliğinin test JVM'ine aktarılması için projenin test görevinde `systemProperties System.properties` benzeri ayar gerekebilir.
- Runner bulunamazsa yalnızca `-Dcucumber.features` eklenir; projenin varsayılan test görevi çalışır ve bu sistem özelliğine göre filtreleme yapması beklenir.

### Cucumber paneli ve indeks

- Sağdaki **Cucumber** tool window: feature → senaryo → adım ağacı, çift tıkla konuma git, **Refresh**.
- **Cucumber Java: Refresh Project Index** komutu projedeki `.feature`, `.java`, `.kt` dosyalarını `search_text` ve `find_files` ile tarayıp önbelleği yeniden kurar.
- Arka planda `documentIndexers` her belge değiştiğinde/kaydedildiğinde indeksi güncel tutar.

## Komutlar

Search Everywhere › Actions (`⇧⇧`) altında **Cucumber Java** kategorisinde:

| Komut | Ne yapar | Kısayol |
| --- | --- | --- |
| Cucumber Java: Refresh Project Index | Proje indeksini yeniden tarar | — |
| Cucumber Java: Open Cucumber Panel | Cucumber görünümünü öne getirir | — |
| Cucumber Java: Run Scenario | Code lens / gutter düğmelerinin çağırdığı çalıştırma komutu (gizli) | — |

## Sorun giderme

| Sorun | Çözüm |
| --- | --- |
| `.oiplugin` kurulmuyor / "signed by an unknown publisher" | İmzalı paket yalnızca yayıncısı topluluk indeksinde kayıtlıysa kurulur. Yerel test için `*-unsigned.oiplugin` paketini **Install Plugin from Package File…** ile kurun veya `openidea-plugin link .` kullanın. |
| Tamamlama/hover boş | Settings › Plugins › Cucumber Java etkin mi? `Refresh Project Index` komutunu çalıştırın; yeni açılan projede indeksin dolması için bir saniye bekleyin. |
| Çalıştırma düğmesi izin hatası veriyor | Settings › Plugins › Cucumber Java › `process:mvn` veya `process:gradle` iznini açın; `mvn`/`gradle` komutunun PATH'te olduğundan emin olun. |
| Gradle'da senaryo filtrelenmiyor | Test görevinde `systemProperties System.properties` ekleyin veya `gradle test` komutunu manuel çalıştırıp inceleyin. |
| Eklenti "Failed" görünüyor | Detaylardaki hata mesajına bakın; `openidea-plugin build` ile yeniden derleyip `Reload from Disk` yapın. |
| Log gerekli | Help › Show Log in Finder / Explorer; `hakanngul.cucumber-java` etiketli satırlara bakın. `RUST_LOG=info,ide_plugin=trace` ile daha ayrıntılı log alın. |

## Sınırlar

- Dil desteği İngilizce ve Türkçe Gherkin anahtar kelimeleriyle sınırlıdır.
- Regex adım desenleri Rust `regex` motoruyla eşlenir; lookaround/geri referans gibi ileri regex özellikleri eşleşmez. Cucumber Expression'lar desteklenir.
- Java analizi hafif tarama + önbellek tabanlıdır; JDT LS'e bağımlı değildir.
- Çalıştırma yalnızca Maven/Gradle köklerinde desteklenir; özel CI/Allure entegrasyonları henüz yoktur.
- TestNG runner'ları (`AbstractTestNGCucumberTests`) algılanır ve Maven/Gradle test filtrelerine eklenir; `testng.xml` suite dosyaları ayrıca okunmaz.

## Geliştirme

```sh
cargo test                         # 33 test, MockHost dahil
openidea-plugin build              # wasm32-wasip2 release + check
openidea-plugin link .             # Settings › Plugins › Reload from Disk
openidea-plugin check              # paketi IDE'nin kuracağı gibi doğrular

# İmzasız manuel test paketi
openidea-plugin pack . --out dist/hakanngul.cucumber-java-0.1.0-unsigned.oiplugin

# Yayın paketi (imzalama anahtarı depo dışında tutulur)
openidea-plugin pack . --key <key-file> --publisher hakanngul --out dist/hakanngul.cucumber-java-0.1.0.oiplugin
```

### Kod düzeni

| Dosya | İçerik |
| --- | --- |
| `src/lib.rs` | `Plugin`, sağlayıcılar, tanılamalar, dosya eylemleri, görünüm, çalıştırma, testler |
| `src/gherkin.rs` | İngilizce/Türkçe Gherkin ayrıştırıcı |
| `src/cucumber_expr.rs` | Cucumber Expression / regex eşleme, snippet üretimi |
| `src/java_steps.rs` | Java/Kotlin anotasyon tarayıcı, runner algılama, Java sınıfına düzenleme |
| `src/format.rs` | Gherkin biçimlendirici |
| `src/cache.rs` | Proje önbelleği ve yol yardımcıları |

### GitHub / yayın

- `.github/workflows/ci.yml`: `cargo test` + `openidea-plugin build`.
- `.github/workflows/release.yml`: `v*` etiketinde `OIPLUGIN_KEY` sırrıyla paketleme, GitHub Release'e yükleme ve kayıt bilgisini yazdırma.
- Topluluk indeksine ekleme: `l0ng-ai/openidea-plugins` deposuna `publishers/hakanngul.toml` (public key, `owners = ["hakanngul"]`) ve `plugins/hakanngul.cucumber-java.toml` (release paket URL'si + SHA-256) ile PR. İmzalı paketin kurulabilmesi için yayıncı anahtarının indekste kayıtlı olması gerekir; anahtar dosyası asla depoya eklenmez.
