# rustyeq

Windows'un tamamı için sade bir ton ayarı: bas, tiz, genişlik ve eğri üzerinde dilediğin kadar bant. Ses işlemeyi
[Equalizer APO](https://sourceforge.net/projects/equalizerapo/) yapar, yani gecikme eklenmez; rustyeq onun ayarını yazar.

![rustyeq](docs/screenshot.png)

- **Eğri tam parametrik.** Çift tıkla bant ekle, sürükle, tekerlekle daralt. Seçili bandın türünü (tepe, alçak raf, yüksek
  raf, alt kesme, üst kesme) ve Hz, dB, Q değerlerini çubuktan değiştir ya da yaz ("1k", "2,5").
- **Ses taşmaz.** Ön kazanç kendiliğinden hesaplanır; ne kadar kısıldığı pencerede yazar.
- **Kulaklığını ya da hoparlörünü adıyla seç.** Yaklaşık 6000 kulaklığın düzeltmesi
  [AutoEq](https://github.com/jaakkopasanen/AutoEq)'dan, 1100 kadar hoparlörünki [spinorama.org](https://www.spinorama.org)'dan
  gelir ve tonunun altında ayrı bir katman olarak uygulanır; kulaklıkların ölçülen yanıtını da eğride görebilirsin.
- **Geri al, yinele.** Ctrl+Z, Ctrl+Y ya da alttaki iki düğme; yapay zekânın yaptığı değişiklik de geri alınır.
- **Hoparlör için:** çalamadığı bölge gösterilir, koruma filtresi açık gelir; alt sınırı ve odanın gürleyen yerlerini
  kulakla bulduran iki test vardır.
- **Çalan ses canlı görünür:** giren, çıkan ve tonun yükselttiği kısım.
- **Tonu kapatıp aç ya da yalnızca farkı dinle.** Hazır ve kendi kaydettiğin tonlar.
- **Equalizer APO'nun durumu her an görünür.** Başlıktaki nokta yeşilse ton duyuluyor. Değilse menüsü nedenini söyler:
  Windows hangi çıkıştan çalıyor, Equalizer APO hangi aygıtlarda kurulu. Aygıt seçiciyi de oradan açarsın.
- **Yapay zekâ ile kullan (MCP).** Asistanın tonu okuyabilir, değiştirebilir, çalan sese bakabilir.

## Kurulum

1. [Equalizer APO](https://sourceforge.net/projects/equalizerapo/)'yu kur ve kurulumda kullandığın ses aygıtını işaretle.
2. [Son sürümden](https://github.com/gelenmedya/rustyeq/releases/latest) `rustyeq-win-Setup.exe` dosyasını indirip çalıştır.
   Dosya imzalı değil; Windows "bilinmeyen yayıncı" derse "Ek bilgi" → "Yine de çalıştır".
3. rustyeq'yu aç ve **Tonu aç**'a bas. Equalizer APO'nun o andaki ayarı `config.rustyeq-backup.txt` olarak saklanır;
   Equalizer APO menüsündeki **Önceki kuruluma dön** onu geri koyar.
4. Başlıktaki **Equalizer APO** noktası kırmızıysa ton duyulmuyordur: menüden **Aygıtları seç** ile Equalizer APO'yu
   çalan aygıta da kur ve bilgisayarı yeniden başlat. Bir ses kartını başka bir USB girişine takmak da Windows'ta yeni bir
   aygıt kaydı açar; Equalizer APO'nun ona yeniden kurulması gerekir.

Windows 10 ya da 11 gerekir. Uygulama kendini GitHub'daki sürümlerden günceller.

**rustyfiles'ın eklenti mağazasından:** Ayarlar > Eklentiler'den rustyeq'yu kurabilirsin. Önce Equalizer APO'yu yukarıdaki gibi kurman gerekir; eklenti onu kurmaz. Bu kopyayı mağaza günceller, rustyeq kendi güncelleme denetimini yapmaz. Ton ve Equalizer APO adımları (3 ve 4) aynıdır.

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
`get_playing_sound`. Her değişiklik elle yapılanla aynı sınırlardan ve aynı otomatik ön kazançtan geçer. Sunucu Equalizer
APO'nun ayarını kendisi devralmaz: önce pencereden **Tonu aç** demiş olman gerekir. `get_tone`, Windows'un çaldığı
aygıtı ve Equalizer APO'nun onda kurulu olup olmadığını da söyler.

## Ne yapar, ne yapmaz

- Sesi kaydetmez, hiçbir yere göndermez. Canlı görüntü için çalan sesi dinler; dinlediği bellekte kalır.
- İnternete iki yerde çıkar: güncelleme denetimi (GitHub Releases) ve çıkış menüsünde arama yaptığında AutoEq ile
  spinorama'nın listeleri ve seçtiğin modelin dosyaları (GitHub). İndirilenler `%APPDATA%\rustyeq\autoeq` altında saklanır.
- Equalizer APO'nun `config.txt` dosyasına yalnızca sen **Tonu aç** dediğinde dokunur; kaldırma işlemi ona dokunmaz.

## Derleme

```
cargo run -p eq-app
cargo test --workspace
powershell -ExecutionPolicy Bypass -File scripts\pack.ps1     # kurulum paketi, vpk gerekir
```

Uygulamayı gerçek ayara dokunmadan denemek için `RUSTYEQ_APO_DIR` (bir klasör, ya da "kurulu değil" için `none`) ve
`RUSTYEQ_CONFIG_DIR` ortam değişkenleri yedek klasörler gösterir. Equalizer APO'nun kendisiyle yapılan testler
`#[ignore]` ile işaretlidir. Yapı ve kararlar: [docs/DESIGN.md](docs/DESIGN.md).

## Teşekkür ve lisanslar

- rustyeq: MIT ([LICENSE](LICENSE)).
- Kulaklık düzeltmeleri ve ölçümler: [AutoEq](https://github.com/jaakkopasanen/AutoEq) (Jaakko Pasanen, MIT) ve onun
  derlediği ölçüm kaynakları (oratory1990, crinacle, Rtings ve diğerleri). rustyeq bu veriyi içinde taşımaz, seçtiğinde indirir.
- Hoparlör düzeltmeleri: [spinorama.org](https://www.spinorama.org) ([depo](https://github.com/spinorama-org/spinorama));
  ölçüm verisi [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) ile lisanslıdır: ticari olmayan kullanım,
  kaynak göstererek. Ölçümü yapan (Audio Science Review, Erin's Audio Corner, üreticiler) seçtiğin modelin yanında yazar.
  rustyeq bu veriyi de içinde taşımaz.
- Ses motoru: [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) (GPL v2); ayrı kurulur.
- Arayüz: [GPUI](https://www.gpui.rs) ve gpui-component. Kurulum ve güncelleme: [Velopack](https://velopack.io) (MIT).
- Yazı tipleri: Bricolage Grotesque ve Cal Sans UI (SIL Open Font License 1.1, metinleri `crates/eq-app/assets/fonts` içinde).

---

## In English

rustyeq is a simple system-wide tone control for Windows: bass, treble, width, and as many bands on the curve as you
like. [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) does the audio processing (no added latency);
rustyeq writes its configuration.

- **A fully parametric curve.** Double-click to add a band, drag it, narrow it with the wheel; change the selected band's
  kind (peak, low shelf, high shelf, high-pass, low-pass) and type its Hz, dB and Q.
- **No clipping.** The preamp is computed for you, and the window says how much loudness it cost.
- **Equalizer APO's state at a glance.** A green dot in the header means the tone is heard; otherwise its menu says why
  (which output Windows plays through, which devices carry Equalizer APO) and opens Equalizer APO's device selector.
- **Pick your headphones or speakers by name.** Corrections for about 6000 headphones come from
  [AutoEq](https://github.com/jaakkopasanen/AutoEq) and for about 1100 loudspeakers from
  [spinorama.org](https://www.spinorama.org) (measurement data CC BY-NC-SA 4.0), and sit under your tone as a layer of their own.
- **Undo and redo**, including what an assistant changed.
- **For loudspeakers:** the range they cannot play is shown and protected, and two by-ear tests find their lower limit
  and where the room booms.
- **The playing sound is drawn live**, before and after the tone.
- **MCP:** `rustyeq.exe --mcp` lets an AI assistant read and change the tone and look at what is playing.

Install Equalizer APO for your output device, then run `rustyeq-win-Setup.exe` from the
[latest release](https://github.com/gelenmedya/rustyeq/releases/latest) (unsigned: "More info" → "Run anyway"), open
rustyeq and press **Tonu aç**. Your previous Equalizer APO configuration is kept as `config.rustyeq-backup.txt` and can
be put back from the tone menu. The interface is in Turkish and English and follows Windows' language.

From rustyfiles' add-on store: install rustyeq under Settings > Add-ons. Equalizer APO has to be installed first (as above); the add-on does not install it. The store updates this copy, and rustyeq does not check for updates on its own. Opening it and pressing **Tonu aç** works the same.

It records nothing and sends nothing. It reaches the network for two things only: the update check, and the lists and files of
AutoEq and spinorama when you search for what you listen on. MIT licensed; third-party credits are listed above.
