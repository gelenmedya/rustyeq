<p align="center">
  <a href="README.md">English</a> ·
  <b>Türkçe</b>
</p>

<h1 align="center">rustyeq</h1>

<p align="center">
  <b>Windows'un tamamı için bir ton ayarı.</b><br>
  Bas, tiz, genişlik ve tam parametrik bir eğri; 6000 kulaklığın ve 1100 hoparlörün düzeltmesiyle.<br>
  Rust ile yazıldı; kendi ses motoru Windows'un ses yolunun içinde çalışır, gecikme eklemez. <a href="https://sourceforge.net/projects/equalizerapo/">Equalizer APO</a> ile de çalışır.
</p>

<img alt="rustyeq: Bas ve Tiz kadranları, bantlarıyla parametrik eğri ve arkasında canlı çizilen çalan sesle ton penceresi" src="docs/screenshot.png" width="100%">

<p align="center">
  <a href="https://github.com/gelenmedya/rustyeq/releases/latest"><img alt="Son sürüm" src="https://img.shields.io/github/v/release/gelenmedya/rustyeq?label=indir&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyeq/releases"><img alt="İndirme sayısı" src="https://img.shields.io/github/downloads/gelenmedya/rustyeq/total?label=indirme&labelColor=232326&color=3d3d44"></a>
  <img alt="Windows 10 ve 11" src="https://img.shields.io/badge/Windows-10_%7C_11-3d3d44?labelColor=232326">
  <img alt="49 dil" src="https://img.shields.io/badge/dil-49-3d3d44?labelColor=232326">
  <a href="LICENSE"><img alt="MIT lisansı" src="https://img.shields.io/badge/lisans-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyeq/releases/latest"><img alt="Windows için indir" src="https://img.shields.io/badge/Windows_i%C3%A7in_indir-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <br>
  <a href="https://discord.gg/rustyfiles"><img alt="Discord'a katıl" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="GitHub'da sponsor ol" src="https://img.shields.io/badge/Sponsor_ol-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Bir kahve ısmarla" src="https://img.shields.io/badge/Bir_kahve_%C4%B1smarla-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Tek kişinin işi; <a href="https://github.com/gelenmedya/rustyfiles">rustyfiles</a>'ı yazanın. rustyeq müziğini daha iyi duyuruyorsa desteklemeyi düşünebilirsin.</sub>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Bilgisayardaki her ses</b><br>
      Müzik, film, oyun ve görüşme aynı tondan geçer. rustyeq'nun motoru Windows'un kendi ses
      yolunda çalışır; gecikmeye hiçbir şey eklenmez.
    </td>
    <td width="33%" valign="top">
      <b>Kulaklığın adıyla</b><br>
      Modeli yaz: düzeltmesi AutoEq'dan ya da spinorama.org'dan gelir, tonunun altına ayrı bir
      katman olarak oturur. Bas ve tiz senin kalır.
    </td>
    <td width="33%" valign="top">
      <b>Ücretsiz ve senin</b><br>
      Hesap yok, reklam yok; hiçbir şey kaydetmez, hiçbir yere göndermez. MIT lisanslı, her
      satırı burada.
    </td>
  </tr>
</table>

## Ne yapar

- **Eğri tam parametrik.** Çift tıkla bant ekle, sürükle, tekerlekle daralt. Seçili bandın türünü (tepe, alçak raf, yüksek
  raf, alt kesme, üst kesme) ve Hz, dB, Q değerlerini çubuktan değiştir ya da yaz ("1k", "2,5").
- **Ses taşmaz.** Ön kazanç kendiliğinden hesaplanır; ne kadar kısıldığı pencerede yazar.
- **Kulaklığını ya da hoparlörünü adıyla seç.** Yaklaşık 6000 kulaklığın düzeltmesi
  [AutoEq](https://github.com/jaakkopasanen/AutoEq)'dan, 1100 kadar hoparlörünki [spinorama.org](https://www.spinorama.org)'dan
  gelir. Kulaklıkların ölçülen yanıtını da eğride görebilirsin.
- **Geri al, yinele.** <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Y</kbd> ya da alttaki iki düğme; yapay zekânın
  yaptığı değişiklik de geri alınır.
- **Hoparlör için:** çalamadığı bölge gösterilir, koruma filtresi açık gelir; alt sınırı ve odanın gürleyen yerlerini
  kulakla bulduran iki test vardır.
- **Çalan ses canlı görünür:** giren, çıkan ve tonun yükselttiği kısım.
- **Tonu kapatıp aç ya da yalnızca farkı dinle.** Hazır ve kendi kaydettiğin tonlar.
- **Kendi motoru.** Rust ile sıfırdan yazıldı: ton değişince 10 ms'de yumuşakça geçer (tık yok), filtreler 64 bit, ses
  çalarken ne bellek ayrılır ne kilit beklenir. Ayrıntısı: [Motor](#motor).
- **Motorun durumu her an görünür.** Başlıktaki nokta yeşilse ton duyuluyor. Değilse menüsü nedenini söyler.
- **Yapay zekâ ile kullan (MCP).** Asistanın tonu okuyabilir, değiştirebilir, çalan sese bakabilir.
- **49 dil**, Windows'un diline göre.

## Kurulum

1. [Son sürümden](https://github.com/gelenmedya/rustyeq/releases/latest) `rustyeq-win-Setup.exe` dosyasını indirip çalıştır.
   Dosya henüz imzalı değil; Windows "Windows bilgisayarınızı korudu" derse **Ek bilgi**, sonra **Yine de çalıştır**.
2. rustyeq'yu aç ve **rustyeq motorunu kur**'a bas. Windows yönetici izni ister; ses hizmeti yeniden başlarken ses bir an
   kesilir. Motor, Windows'un çaldığı aygıta kurulur.

Windows 10 ya da 11 gerekir. Uygulama kendini buradaki sürümlerden günceller.

**Ses kartını başka bir USB girişine mi taktın?** Windows onu yeni bir aygıt olarak kaydeder: motoru motor menüsünden
(başlıktaki nokta) ona da kur.

**Equalizer APO zaten kurulu mu?** rustyeq onu kullanmaya devam edebilir: **Ayarlar › Equalizer APO'yu da kullan**.
Kapalıyken (varsayılan) kurulu Equalizer APO'ya düz ayar yazılır, sese bir şey katmaz. İkisinin bulunduğu aygıtta motor,
Equalizer APO'nun karıştırma sonrası yerini alır (kaldırılınca geri koyar). Ayar açıkken motor menüsündeki **Tonu çalan**
seçimiyle tonu ikisinden hangisinin uygulayacağını anında seçip karşılaştırabilirsin.

**Motoru başka bir çıkışa kurmak** için motor menüsünü (başlıktaki nokta) aç: bağlı her çıkış, motorun ondaki durumu ve
**Kur** ya da **Kaldır** düğmesiyle orada listelenir.

**rustyfiles'ın eklenti mağazasından:** [rustyfiles](https://github.com/gelenmedya/rustyfiles)'ta Ayarlar › Eklentiler ›
rustyeq › **Kur**. Bu kopyayı mağaza günceller, rustyeq kendi güncelleme denetimini yapmaz.

## Motor

Bir Audio Processing Object (APO): Windows'un kendi efektleri ve Equalizer APO ile aynı türden bir eklenti. Windows'un
ses motoru (`audiodg.exe`) onu aygıtın çaldığı her seste çalıştırır. Geliştiricinin bilgisayarında Equalizer APO ile
ölçüldü: ikisi aynı tonu 0,1 dB içinde verir.

- Ton değişince eski ve yeni filtreler 10 ms boyunca karıştırılarak geçilir; ses işlenirken bellek ayrılmaz, kilit
  beklenmez. Filtre durumu 64 bit, denormal sayılar sıfırlanır, bütün kanallar tek geçişte işlenir.
- İçinde bir hata olursa sesi olduğu gibi geçirir; bilgisayarın sesini düşürmez.
- Ne yaptığını (aygıt, örnekleme hızı, kanal, çaldığı ton) `%ProgramData%\rustyeq\engine` altına yazar; pencere tonun
  gerçekten duyulup duyulmadığını buradan bilir.
- **Equalizer APO gibi Microsoft imzalı değildir**; kurulum bu yüzden `DisableProtectedAudioDG` ayarını açar (Equalizer
  APO da açar). Korumalı (DRM'li) içerik oynatan bazı programlar o zaman çalmayı reddedebilir.
- Kaldırınca (motor menüsünde **Bu aygıttan kaldır**) yerinde ne vardıysa geri konur.

Nasıl yapıldığı: [docs/ENGINE.md](docs/ENGINE.md).

## Yapay zekâ ile kullanım (MCP)

`rustyeq.exe --mcp`, [Model Context Protocol](https://modelcontextprotocol.io) sunucusu olarak çalışır; pencere açık olmak
zorunda değildir, açıksa değişiklik bir saniye içinde pencerede görünür. Ton menüsündeki **Yapay zekâ bağlantısını
kopyala** gereken ayarı panoya koyar:

```json
{
  "mcpServers": {
    "rustyeq": {
      "command": "C:\\Users\\<sen>\\AppData\\Local\\rustyeq\\current\\rustyeq.exe",
      "args": ["--mcp"]
    }
  }
}
```

Araçlar: `get_tone`, `set_tone`, `list_tones`, `apply_tone`, `save_tone`, `search_outputs`, `set_output`,
`get_playing_sound`. Her değişiklik elle yapılanla aynı sınırlardan ve aynı otomatik ön kazançtan geçer. Sunucu kendiliğinden
hiçbir şey kurmaz: motor pencereden kurulur. `get_tone`, Windows'un çaldığı aygıtı da söyler.

## Ne yapar, ne yapmaz

- Sesi kaydetmez, hiçbir yere göndermez. Canlı görüntü için çalan sesi dinler; dinlediği bellekte kalır.
- İnternete iki yerde çıkar: güncelleme denetimi (GitHub Releases) ve çıkış menüsünde arama yaptığında AutoEq ile
  spinorama'nın listeleri ve seçtiğin modelin dosyaları (GitHub). İndirilenler `%APPDATA%\rustyeq\autoeq` altında saklanır.
  Ayrıntısı: [PRIVACY.md](PRIVACY.md).
- Equalizer APO'nun `config.txt` dosyasına yalnızca sen onun menüsünde **Tonu aç** dediğinde dokunur; kaldırma işlemi ona
  dokunmaz.

<details>
<summary><b>Kaynaktan derleme</b></summary>

[Rust](https://rustup.rs) (stable) ve "Desktop development with C++" iş yüküyle Visual Studio Build Tools gerekir.

```powershell
git clone https://github.com/gelenmedya/rustyeq
cd rustyeq
cargo run -p eq-app
cargo test --workspace
cargo build -p eq-apo --profile engine                        # motor DLL'i (audiodg içinde hata durdurmamalı, geri sarmalı)
powershell -ExecutionPolicy Bypass -File scripts\pack.ps1     # kurulum paketi, vpk gerekir
```

Uygulamayı gerçek ayara dokunmadan denemek için `RUSTYEQ_APO_DIR` (bir klasör, ya da "kurulu değil" için `none`) ve
`RUSTYEQ_CONFIG_DIR` ortam değişkenleri başka klasörler gösterir. Equalizer APO'nun kendisiyle yapılan testler
`#[ignore]` ile işaretlidir. Yapı ve kararlar: [docs/DESIGN.md](docs/DESIGN.md).

</details>

## Katkı

Hata bildirimleri ve pull request'ler açık: [CONTRIBUTING.md](CONTRIBUTING.md). Güvenlik sorunları gizli bildirilir,
[SECURITY.md](SECURITY.md) nasıl olduğunu anlatır. Soru ve fikirler: [Discussions](https://github.com/gelenmedya/rustyeq/discussions)
ya da rustyeq'nun rustyfiles ile paylaştığı [Discord](https://discord.gg/rustyfiles).

## Destekçiler

rustyeq ücretsizdir ve öyle kalacak. Çalışmasını desteklemek istersen:
[GitHub Sponsors](https://github.com/sponsors/gelenmedya) ya da [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Teşekkürler!

## Teşekkür ve lisanslar

- rustyeq: MIT ([LICENSE](LICENSE)).
- Kulaklık düzeltmeleri ve ölçümler: [AutoEq](https://github.com/jaakkopasanen/AutoEq) (Jaakko Pasanen, MIT) ve onun
  derlediği ölçüm kaynakları (oratory1990, crinacle, Rtings ve diğerleri). rustyeq bu veriyi içinde taşımaz, seçtiğinde indirir.
- Hoparlör düzeltmeleri: [spinorama.org](https://www.spinorama.org) ([depo](https://github.com/spinorama-org/spinorama));
  ölçüm verisi [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) ile lisanslıdır: ticari olmayan kullanım,
  kaynak göstererek. Ölçümü yapan (Audio Science Review, Erin's Audio Corner, üreticiler) seçtiğin modelin yanında yazar.
  rustyeq bu veriyi de içinde taşımaz.
- [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) (Jonas Thedering, GPL v2): rustyeq onun üstünde bir
  pencere olarak başladı ve hâlâ onunla da çalışır; ayrı kurulur. Kaynağı, sistem çapında bir efektin Windows'ta nasıl
  yaşadığını gösterdi; rustyeq'nun motoru sıfırdan yazıldı ve onunla hiçbir kodu paylaşmaz.
- Arayüz: [GPUI](https://www.gpui.rs) ve gpui-component. Kurulum ve güncelleme: [Velopack](https://velopack.io) (MIT).
- Yazı tipleri: Bricolage Grotesque ve Cal Sans UI (SIL Open Font License 1.1, metinleri `crates/eq-app/assets/fonts` içinde).
