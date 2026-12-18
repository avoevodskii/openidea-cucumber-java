# Cucumber Java for OpenIDEA

Java test otomasyonu için OpenIDEA eklentisi: `.feature` dosyalarında adım tamamlama, hover dokümantasyonu, Scenario Outline / veri tablosu denetimleri, Java adım tanımı üretme, biçimlendirme, proje adım indeksi ve Maven/Gradle üzerinden senaryo çalıştırma.

- Eklenti API'si: `^1.24` (OpenIDEA **v0.1.61+**)
- Kimlik: `hakanngul.cucumber-java`
- Kategoriler: `frameworks`, `tools`
- Paket boyutu: ~1.4 MiB (`dist/plugin.wasm`)

## Özellikler

### Düzenleyici (`.feature` / Gherkin)
- **Adım tamamlama**: Projedeki Java/Kotlin `@Given` / `@When` / `@Then` / `@And` / `@But` / `@Step` tanımlarından okunabilir etiketler ve canlı şablon (snippet) önerileri (`<string>`, `<int>`, `<float>`, `<word>`, düzenli ifade grupları için sekme durakları). Projede kullanılan adım metinleri ve etiketler (`@tag`) de tamamlanır.
- **Hover**: Bir adımın üzerine gelince eşleşen adım tanım(lar)ı, dosya:satır, metot adı ve yakalanan argüman değerleri görünür. Belirsiz (birden fazla tanım eşleşen) adımlar işaretlenir.
- **Tanılama (Problems)**:
  - Belirsiz adım: birden fazla tanım eşleşirse hata + ilgili tanım konumları.
  - Scenario Outline: Examples tablosu olmayan outline, Examples sütununda karşılığı olmayan `<param>`, kullanılmayan Examples sütunu, satır hücre sayısı uyuşmazlığı.
  - Normal senaryoda `<param>` kullanımı.
  - Adım veri tablolarında başlıkla uyuşmayan satır hücre sayısı.
- **Hızlı düzeltme (Alt+Enter)**: Tanımsız adım(lar) için `Cucumber Java: Create step definition for '…'` veya `Create N undefined step definitions`.
  - Mevcut adım dosyasına, feature adıyla eşleşen dosya önceliğiyle (yoksa en çok tanım içeren dosyaya) metot ve `@Annotation` eklenir; eksik `io.cucumber.java.en.*` import'ları konur.
  - Hiç adım dosyası yoksa `src/test/java/steps/StepDefinitions.java` oluşturulur.
  - Adım metni Cucumber Expression'a çevrilir: tırnaklı metinler `{string}`, sayılar `{int}`/`{float}`.
- **Biçimlendirme**: Reformat Code / format on save; bölüm girintileri, hizalanmış tablolar, tek boş satıra indirme, doc string hizası.
- **Yapı (Structure)**: Feature, Rule, Scenario/Scenario Outline/Background, Examples sembolleri; Scenario Outline `<param>` vurgulama (aynı parametreler ve Examples sütunu).
- **Çalıştırma**: Feature satırında `Run Feature` code lens; her senaryo satırında `Run Scenario` gutter düğmesi. Maven (`pom.xml`) veya Gradle (`build.gradle`/`build.gradle.kts`) projelerinde `-Dcucumber.features=<dosya>[:satır]` argümanıyla çalıştırır; algılanan runner sınıfı varsa `-Dtest=<FQCN>` / `--tests <FQCN>` da eklenir.
- **Cucumber paneli**: Sağ tarafta feature -> senaryo -> adım ağacı; çift tıkla konuma gider, `Refresh` ile indeksi yeniler. Durum satırında feature/senaryo/adım tanımı sayıları.

### Proje indeksi
- `documentIndexers` kancası açık `.feature`, `.java`, `.kt` dosyalarını arka planda önbelleğe alır; sağlayıcılar 50 ms bütçesi içinde bu bellek içi önbellekten yanıt verir.
- `Cucumber Java: Refresh Project Index` komutu projeyi `find_files` + `search_text` ile tarayıp önbelleği yeniden kurar.

## Kurulum

### Paket olarak
```sh
openidea-plugin build
openidea-plugin check
openidea-plugin link .          # geliştirme için klasörü bağlar
```
Üretilen `dist/` ve manifestten `.oiplugin` paketi için `openidea-plugin pack . --key <anahtar> --publisher hakanngul --out dist/` kullanın. OpenIDEA'da **Settings › Plugins** üzerinden paketi kurun veya bağlı klasörü onaylayın.

### İzinler
| Yetki | Tür | Neden |
| --- | --- | --- |
| `project.read` | gerekli (düşük risk) | `.feature`/`.java`/`.kt` dosyalarını okumak, proje sembollerini taramak, tanılama yayınlamak, konum açmak |
| `process:mvn` | isteğe bağlı (yüksek risk) | Senaryo/feature çalıştırmak için `mvn test` başlatmak |
| `process:gradle` | isteğe bağlı (yüksek risk) | Senaryo/feature çalıştırmak için `gradle test` başlatmak |

`process:` izinleri verilmezse düzenleme, tamamlama, tanılama ve biçimlendirme özellikleri çalışmaya devam eder; yalnızca çalıştırma düğmeleri çalışmaz.

## Çalıştırma ayrıntıları

- Maven: `mvn test -Dcucumber.features=<göreli-yol>[:satır] [-Dtest=<Runner>]`
- Gradle: `gradle test [--tests <Runner>] -Dcucumber.features=<göreli-yol>[:satır]`
- Runner algılama: `@RunWith(Cucumber.class)`, `@Cucumber`, `@Suite` + `@IncludeEngines("cucumber")` veya `io.cucumber.junit.platform.engine` içeren sınıflar.
- Gradle'da `-Dcucumber.features` sistem özelliğinin test JVM'ine aktarılması için projenin `test` görevinde `systemProperties System.properties` gibi bir yapılandırma gerekebilir. Runner bulunamazsa yalnızca `-Dcucumber.features` eklenir; projenin varsayılan test görevi çalışır.
- Çalıştırma düğmesi `run-scenario` komutunu çağırır; komut yalnızca Maven/Gradle proje kökünde çalışır.

## Geliştirme

Gereksinimler: Rust (`rustup`), `wasm32-wasip2` hedefi ve `openidea-plugin` aracı (`cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin`).

```sh
cargo test                         # 30 birim testi, MockHost dahil
openidea-plugin build              # wasm32-wasip2 release + check
openidea-plugin link .             # Settings › Plugins › Reload from disk
openidea-plugin check              # paketi IDE'nin kuracağı gibi doğrular
```

Kod düzeni:
| Dosya | İçerik |
| --- | --- |
| `src/lib.rs` | `Plugin`, sağlayıcılar, tanılamalar, dosya eylemleri, görünüm, çalıştırma, testler |
| `src/gherkin.rs` | İngilizce/Türkçe Gherkin ayrıştırıcı (senaryo, adım, tablo, Examples, doc string, placeholder) |
| `src/cucumber_expr.rs` | Cucumber Expression / regex eşleme, snippet üretimi, adım metninden desen üretme |
| `src/java_steps.rs` | Java/Kotlin anotasyon tarayıcı, runner algılama, Java sınıfına metot/import ekleme |
| `src/format.rs` | Gherkin biçimlendirici |
| `src/cache.rs` | Proje önbelleği ve yol yardımcıları |

## Bilinen sınırlar / sonraki adımlar

- Regex adım desenlerinde Rust `regex` motoruyla uyumlu sözdizimi desteklenir; lookaround/geri referans gibi özellikler eşleşmez (nadiren kullanılır). Cucumber Expression'lar tam olarak desteklenir.
- Dil desteği İngilizce ve Türkçe Gherkin anahtar kelimeleriyle sınırlıdır.
- Java analizi hafif tarama + önbellek tabanlıdır; JDT LS'e bağımlı değildir. Eklenti örneği yeniden yüklendiğinde/açıldığında önbellek indeksleyiciden veya `Refresh` komutundan dolar.
- Faz 3 fikirleri: Allure/rapor görüntüleyici, flaky test geçmişi, CI sonuçlarını çekme, TestNG'ye özel özellikler.

## Lisans

MIT — bkz. [LICENSE](LICENSE).
