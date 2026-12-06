<!-- lang:en -->
## FileNavigation v0.1.17

- Enabled system proxy discovery for update checks and installer downloads, including Windows proxy settings.
- Added signed download fallback, a 15-second inactivity timeout and a separate 15-minute download limit. Cached manifests must match the version shown before installation.
- Release manifests now prefer public download URLs and retain matching asset API fallbacks. Replaced the failing Statically metadata endpoint and added release-time asset/signature validation.
<!-- /lang -->

<!-- lang:zh-CN -->
## FileNavigation v0.1.17

- 为更新检查与安装包下载启用系统代理发现，支持 Windows 系统代理设置。
- 新增保留签名校验的下载回退、15 秒无数据超时及独立的 15 分钟下载上限；安装前要求清单版本与界面显示一致。
- 发布清单优先使用普通 Release 下载地址，并保留对应 Asset API 备用地址；替换失效的 Statically 清单源，增加发布时资产与签名匹配检查。
<!-- /lang -->

<!-- lang:zh-TW -->
## FileNavigation v0.1.17

- 為更新檢查與安裝套件下載啟用系統代理探索，支援 Windows 系統代理設定。
- 新增保留簽章驗證的下載備援、15 秒無資料逾時及獨立的 15 分鐘下載上限；安裝前要求清單版本與介面顯示一致。
- 發布清單優先使用一般 Release 下載位址，並保留對應的 Asset API 備援位址；替換失效的 Statically 清單來源，加入發布時資產及簽章配對檢查。
<!-- /lang -->

<!-- lang:es -->
## FileNavigation v0.1.17

- Activada la detección del proxy del sistema para comprobar y descargar actualizaciones, incluida la configuración de Windows.
- Añadidas rutas alternativas con verificación de firma, 15 segundos de espera sin datos y un límite de descarga de 15 minutos. La versión debe coincidir con la mostrada.
- Los manifiestos priorizan las URL públicas y conservan la API del mismo archivo como alternativa. Se sustituyó Statically y se valida la correspondencia entre archivos y firmas al publicar.
<!-- /lang -->

<!-- lang:fr -->
## FileNavigation v0.1.17

- Prise en charge du proxy système pour la vérification et le téléchargement des mises à jour, y compris les paramètres Windows.
- Ajout de téléchargements de secours avec vérification des signatures, délai de 15 secondes sans données et limite de 15 minutes. La version doit correspondre à celle affichée.
- Les manifestes privilégient les liens publics et conservent l’API du même fichier en secours. Remplacement de Statically et validation des fichiers/signatures à la publication.
<!-- /lang -->

<!-- lang:de -->
## FileNavigation v0.1.17

- System-Proxy-Erkennung für Updateprüfungen und Downloads aktiviert, einschließlich der Windows-Proxyeinstellungen.
- Signierte Download-Ausweichpfade, 15 Sekunden Leerlaufzeit und ein separates Downloadlimit von 15 Minuten hinzugefügt. Die Version muss der angezeigten entsprechen.
- Manifeste bevorzugen öffentliche Download-URLs und behalten die passende Asset-API als Ausweichpfad. Statically ersetzt und Zuordnung von Dateien und Signaturen bei Veröffentlichung geprüft.
<!-- /lang -->

<!-- lang:ja -->
## FileNavigation v0.1.17

- 更新確認とインストーラーのダウンロードでシステムプロキシを検出するようにし、Windows の設定にも対応しました。
- 署名検証を維持したダウンロードの切り替え、無通信15秒のタイムアウト、全体15分の制限を追加しました。インストール前に表示中のバージョンとの一致を確認します。
- 公開ダウンロードURLを優先し、同じ資産のAPIを予備として保持します。Statically を置き換え、公開時の資産と署名の対応確認を追加しました。
<!-- /lang -->

<!-- lang:ko -->
## FileNavigation v0.1.17

- Windows 설정을 포함하여 업데이트 확인과 설치 파일 다운로드에 시스템 프록시 감지를 활성화했습니다.
- 서명 검증을 유지하는 다운로드 대체 경로, 15초 무응답 제한 및 별도 15분 다운로드 제한을 추가했습니다. 설치 전 표시된 버전과 일치해야 합니다.
- 공개 다운로드 URL을 우선하고 동일 파일의 API 주소를 대체 경로로 유지합니다. Statically를 교체하고 게시 시 파일과 서명 일치 검사를 추가했습니다.
<!-- /lang -->

<!-- lang:pt-BR -->
## FileNavigation v0.1.17

- Ativada a detecção do proxy do sistema para verificar e baixar atualizações, incluindo as configurações do Windows.
- Adicionadas rotas alternativas com verificação de assinatura, limite de 15 segundos sem dados e de 15 minutos para download. A versão deve corresponder à exibida.
- Os manifestos priorizam URLs públicas e mantêm a API do mesmo arquivo como alternativa. Statically substituído e correspondência de arquivos e assinaturas validada na publicação.
<!-- /lang -->

<!-- lang:ru -->
## FileNavigation v0.1.17

- Включено обнаружение системного прокси для проверки и скачивания обновлений, включая настройки Windows.
- Добавлены резервные пути с проверкой подписи, тайм-аут 15 секунд без данных и общий лимит 15 минут. Перед установкой версия должна совпадать с показанной.
- Манифесты предпочитают публичные ссылки, сохраняя API того же файла как резерв. Statically заменён; при публикации проверяется соответствие файлов и подписей.
<!-- /lang -->

<!-- lang:ar -->
## FileNavigation v0.1.17

- تفعيل اكتشاف وكيل النظام لفحص التحديثات وتنزيلها، بما في ذلك إعدادات Windows.
- إضافة مسارات تنزيل بديلة مع التحقق من التوقيع، ومهلة 15 ثانية دون بيانات وحد تنزيل 15 دقيقة. يجب أن تطابق النسخة المعروضة قبل التثبيت.
- تفضيل روابط التنزيل العامة مع إبقاء واجهة API للملف نفسه بديلا. استبدال Statically والتحقق من تطابق الملفات والتوقيعات عند النشر.
<!-- /lang -->

<!-- lang:hi -->
## FileNavigation v0.1.17

- अपडेट जाँच और इंस्टॉलर डाउनलोड में Windows सेटिंग सहित सिस्टम प्रॉक्सी पहचान सक्षम की गई।
- हस्ताक्षर सत्यापन के साथ वैकल्पिक डाउनलोड, 15 सेकंड बिना डेटा की सीमा और अलग 15 मिनट की डाउनलोड सीमा जोड़ी गई। स्थापना से पहले संस्करण स्क्रीन से मेल खाना चाहिए।
- मैनिफ़ेस्ट सार्वजनिक डाउनलोड URL को प्राथमिकता देते हैं और उसी फ़ाइल का API विकल्प रखते हैं। Statically बदला गया और प्रकाशन के समय फ़ाइल व हस्ताक्षर मिलान की जाँच जोड़ी गई।
<!-- /lang -->

<!-- lang:it -->
## FileNavigation v0.1.17

- Attivato il rilevamento del proxy di sistema per controlli e download degli aggiornamenti, incluse le impostazioni Windows.
- Aggiunti percorsi alternativi con verifica della firma, timeout di 15 secondi senza dati e limite totale di 15 minuti. La versione deve coincidere con quella visualizzata.
- I manifesti preferiscono URL pubblici e mantengono l’API dello stesso file come alternativa. Sostituito Statically e aggiunta la convalida di file e firme alla pubblicazione.
<!-- /lang -->

<!-- lang:nl -->
## FileNavigation v0.1.17

- Systeemproxydetectie ingeschakeld voor updatecontroles en downloads, inclusief Windows-instellingen.
- Downloadalternatieven met handtekeningcontrole toegevoegd, met 15 seconden zonder gegevens en een totale limiet van 15 minuten. De versie moet overeenkomen met de getoonde versie.
- Manifesten geven voorrang aan openbare download-URL’s en behouden de API van hetzelfde bestand als alternatief. Statically vervangen en bestanden/handtekeningen bij publicatie gecontroleerd.
<!-- /lang -->

<!-- lang:tr -->
## FileNavigation v0.1.17

- Windows ayarları dahil güncelleme kontrolü ve indirme için sistem proxy algılama etkinleştirildi.
- İmza doğrulamalı alternatif indirme yolları, 15 saniye veri gelmeme ve ayrı 15 dakika indirme sınırı eklendi. Kurulumdan önce sürüm ekrandakiyle eşleşmelidir.
- Manifestler herkese açık indirme URL’lerini tercih eder ve aynı dosyanın API adresini yedek tutar. Statically değiştirildi; yayında dosya/imza eşleşmesi doğrulanır.
<!-- /lang -->

<!-- lang:vi -->
## FileNavigation v0.1.17

- Bật phát hiện proxy hệ thống khi kiểm tra và tải cập nhật, bao gồm cài đặt Windows.
- Thêm đường tải dự phòng có xác minh chữ ký, giới hạn 15 giây không có dữ liệu và tổng thời gian tải 15 phút. Phiên bản phải khớp với phiên bản hiển thị trước khi cài.
- Ưu tiên URL tải công khai, giữ API của cùng tệp làm dự phòng. Thay Statically và kiểm tra tệp/chữ ký khớp nhau khi phát hành.
<!-- /lang -->

<!-- lang:id -->
## FileNavigation v0.1.17

- Mengaktifkan deteksi proxy sistem untuk pemeriksaan dan unduhan pembaruan, termasuk pengaturan Windows.
- Menambahkan jalur unduhan cadangan dengan verifikasi tanda tangan, batas 15 detik tanpa data dan total 15 menit. Versi harus sesuai dengan yang ditampilkan sebelum instalasi.
- Manifes mengutamakan URL unduhan publik dan menyimpan API file yang sama sebagai cadangan. Mengganti Statically dan memvalidasi kecocokan file/tanda tangan saat rilis.
<!-- /lang -->

<!-- lang:th -->
## FileNavigation v0.1.17

- เปิดใช้การตรวจหาพร็อกซีระบบสำหรับตรวจสอบและดาวน์โหลดอัปเดต รวมการตั้งค่า Windows
- เพิ่มเส้นทางดาวน์โหลดสำรองที่ตรวจลายเซ็น จำกัดช่วงไม่มีข้อมูล 15 วินาทีและเวลารวม 15 นาที ต้องตรงกับเวอร์ชันที่แสดงก่อนติดตั้ง
- ให้ความสำคัญกับ URL ดาวน์โหลดสาธารณะและเก็บ API ของไฟล์เดียวกันเป็นสำรอง เปลี่ยน Statically และตรวจความตรงกันของไฟล์กับลายเซ็นเมื่อเผยแพร่
<!-- /lang -->

<!-- lang:pl -->
## FileNavigation v0.1.17

- Włączono wykrywanie systemowego proxy przy sprawdzaniu i pobieraniu aktualizacji, w tym ustawień Windows.
- Dodano zapasowe ścieżki z weryfikacją podpisu, limit 15 sekund bez danych i 15 minut pobierania. Wersja musi zgadzać się z wyświetlaną przed instalacją.
- Manifesty preferują publiczne adresy pobierania, zachowując API tego samego pliku jako zapasowe. Zastąpiono Statically i dodano kontrolę plików/podpisów przy publikacji.
<!-- /lang -->

<!-- lang:uk -->
## FileNavigation v0.1.17

- Увімкнено виявлення системного проксі для перевірки й завантаження оновлень, зокрема налаштувань Windows.
- Додано резервні шляхи з перевіркою підпису, 15 секунд без даних і загальний ліміт 15 хвилин. Перед установленням версія має збігатися з показаною.
- Маніфести надають перевагу публічним посиланням, зберігаючи API того самого файлу як резерв. Замінено Statically й додано перевірку відповідності файлів і підписів під час публікації.
<!-- /lang -->
