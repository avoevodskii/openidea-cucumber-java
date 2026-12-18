# Backlog — Cucumber Java (OpenIDEA)

## P0 — Topluluk mağazasına yayınla (bekliyor)

- [x] GitHub'da public kaynak deposu aç: `hakanngul/openidea-cucumber-java` (MIT).
- [x] Kalıcı yayıncı anahtarı oluştur (repo dışında sakla):
      `openidea-plugin keygen ~/.config/openidea-cucumber-java/hakanngul.key`
      (çıkan public key'i kaydet; key dosyasını asla repoya koyma).
- [x] İmzalı paketi üret ve doğrula:
      `openidea-plugin pack . --key ~/.config/openidea-cucumber-java/hakanngul.key --publisher hakanngul --out dist/hakanngul.cucumber-java-0.1.0.oiplugin`
      `openidea-plugin check dist/hakanngul.cucumber-java-0.1.0.oiplugin`
      `shasum -a 256 dist/hakanngul.cucumber-java-0.1.0.oiplugin`
- [x] GitHub Release `v0.1.0` oluştur ve `.oiplugin` paketini ekle:
      asset URL `https://github.com/hakanngul/openidea-cucumber-java/releases/download/v0.1.0/hakanngul.cucumber-java-0.1.0.oiplugin`
- [x] GitHub Actions için `OIPLUGIN_KEY` secret'ı ekle (release workflow için; anahtar dosyasının içeriği).
- [x] `l0ng-ai/openidea-plugins` deposuna PR aç: https://github.com/l0ng-ai/openidea-plugins/pull/886
  - `publishers/hakanngul.toml`:
    ```toml
    name = "Hakan Gül"
    owners = ["hakanngul"]
    keys = ["<public key>"]
    revoked-keys = []
    ```
  - `plugins/hakanngul.cucumber-java.toml`:
    ```toml
    repository = "https://github.com/hakanngul/openidea-cucumber-java"
    suggest = ["pom.xml", "build.gradle", "build.gradle.kts"]

    [[versions]]
    version = "0.1.0"
    package = "https://github.com/hakanngul/openidea-cucumber-java/releases/download/v0.1.0/hakanngul.cucumber-java-0.1.0.oiplugin"
    sha256 = "<sha256>"
    ```
  - PR şablonundaki onay listesini doldur.
- [ ] Bakıcı incelemesi ve merge sonrası mağazada görünmesini doğrula (~1 saat).

## P1 — Eklenti yol haritası

- [ ] Ayar sayfası (`settings.schema.json`, Settings › Plugins › Cucumber Java):
      paralel çalıştırma (açık/kapalı + worker sayısı), tag/name filtresi, ek Maven/Gradle argümanları
      (`-Dheadless=false`, `-P...`, `-Dbase.url=...`). Feature dosyasına özel sözdizimi eklenmeyecek;
      paralel ayarının TestNG'de runner `@DataProvider(parallel = true)` gerektirdiği belirtilecek.
- [ ] Test sonuçları paneli: JUnit XML / Surefire raporlarını okuyup son çalıştırma özeti ve başarısız senaryo konumları.
- [ ] Flaky test geçmişi: son çalıştırmaları saklayıp (storage) durum değişimlerini gösterme.
- [ ] Allure rapor görüntüleyici / bağlantısı.
- [ ] CI (GitHub Actions, Jenkins vb.) sonuçlarını çekme (isteğe bağlı `net:` izniyle).
- [x] TestNG desteği: `AbstractTestNGCucumberTests` / `CucumberOptions` runner algılaması ve Maven/Gradle filtreleri.

## P2 — Demo proje

- [ ] `saucedemo-cucumber-demo` için GitHub Actions CI (headless Chrome ile `./mvnw test`).
- [ ] İsteğe bağlı Allure raporlama örneği.
