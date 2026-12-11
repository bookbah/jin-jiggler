# Jin Jiggler

แอป Windows x64 สำหรับขยับเคอร์เซอร์เป็นระยะ เปิดใช้งานจากไฟล์ Portable `.exe` ไฟล์เดียว พัฒนาด้วย Rust และ Slint

![หน้าหลัก Jin Jiggler บน Windows พร้อมเมนู File, Settings และ Help](assets/screenshots/dashboard.png)

## เริ่มใช้งาน

1. เปิด `Jin-Jiggler.exe` หากเริ่มจากซอร์ส ให้ build ตามขั้นตอนด้านล่าง
2. เลือก `Micro`, `Back & forth` หรือ `Circle` ตั้ง `Interval` กับ `Distance` แล้วกด `Start`
3. ใช้ปุ่มหลักหรือคีย์ลัด `Ctrl+Shift+J` เพื่อเริ่ม พัก หรือทำงานต่อ เมื่อเปิด `Pause on activity` ค่าเริ่มต้นคือรอให้เมาส์และคีย์บอร์ดไม่มีอินพุตครบ 60 วินาทีก่อนขยับ
4. กด **×** เพื่อซ่อนหน้าต่างไปที่ System Tray ใช้ **File → Exit** หรือ **Exit** จากเมนู Tray เพื่อปิดแอป

## การตั้งค่า

เปิด **Settings → Open Settings…** จากหน้าหลัก หรือเลือก **Settings** จากเมนู Tray

- **Idle delay** ปรับเวลารอได้ 5–300 วินาที ครั้งละ 5 วินาที ใช้เมื่อเปิด `Pause on activity`
- **Global shortcut** กด **Record** แล้วกดชุดคีย์จริง เช่น `Ctrl+Alt+K` เมื่อคีย์ชน แอปจะแจ้งและเก็บคีย์เดิมไว้ กด `Esc` เพื่อยกเลิก
- **Show tray notification** เปิดหรือปิดการแจ้งเตือนของ Windows เมื่อซ่อนหน้าต่างลง Tray
- **Restore defaults** คืนค่าเริ่มต้นของแอป แอปบันทึกการตั้งค่าอัตโนมัติใน `%LOCALAPPDATA%\JinJiggler\settings.toml`

![หน้าต่าง Settings ของ Jin Jiggler พร้อมการตั้งค่าคีย์ลัด](assets/screenshots/settings.png)

## Build และทดสอบ

ใช้ Rust stable 1.95 ขึ้นไปใน Developer PowerShell ที่มี Visual C++ Build Tools และ Windows SDK

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
New-Item -ItemType Directory -Path dist -Force | Out-Null
Copy-Item -LiteralPath 'target\x86_64-pc-windows-msvc\release\jin-jiggler.exe' -Destination 'dist\Jin-Jiggler.exe'
```

ไฟล์สำหรับใช้งานอยู่ที่ `dist\Jin-Jiggler.exe`

```powershell
cargo fmt --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --target x86_64-pc-windows-msvc
```

การทดสอบ Win32 ต่อไปนี้ใช้เดสก์ท็อป Windows ที่เปิดอยู่ โดยขยับเคอร์เซอร์ 2 พิกเซลแล้วคืนตำแหน่ง

```powershell
cargo test --locked --target x86_64-pc-windows-msvc sendinput_moves_and_only_external_input_counts_as_activity -- --ignored
```

## สัญญาอนุญาต

ซอร์สของ Jin Jiggler ใช้ [MIT License](LICENSE) ไลบรารีที่ใช้มีสัญญาอนุญาตตามแต่ละโครงการ

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev/)

แสดงป้ายเครดิตบนหน้าสาธารณะที่ใช้เผยแพร่แอปตาม [เงื่อนไข Slint Royalty-free License](https://slint.dev/terms-and-conditions)
