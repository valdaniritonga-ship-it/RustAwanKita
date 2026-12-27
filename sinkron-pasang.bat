@echo off
rem Jalankan sekali. Butuh rclone (winget install Rclone.Rclone)
set /p URL=Alamat server (contoh http://172.16.144.60:10090): 
set /p PW=Password admin: 
rclone config create awankita webdav url=%URL%/dav vendor=other user=admin pass=%PW% || goto :eof
mkdir "%USERPROFILE%\AwanKita" 2>nul
rclone bisync "%USERPROFILE%\AwanKita" awankita: --resync --create-empty-src-dirs || goto :eof
schtasks /create /f /sc minute /mo 5 /tn AwanKitaSync /tr "\"%~dp0sinkron.bat\""
