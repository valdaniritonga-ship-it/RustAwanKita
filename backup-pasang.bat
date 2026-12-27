@echo off
rem Backup satu arah tiap hari jam 20:00. Jalankan sinkron-pasang.bat dulu.
set /p SRC=Folder yang di-backup (contoh D:\Foto): 
> "%~dp0backup.bat" echo rclone copy "%SRC%" "awankita:Backup/%COMPUTERNAME%" --log-file "%%USERPROFILE%%\awankita-backup.log"
schtasks /create /f /sc daily /st 20:00 /tn AwanKitaBackup /tr "\"%~dp0backup.bat\""
