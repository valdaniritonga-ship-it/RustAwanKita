@echo off
rclone bisync "%USERPROFILE%\AwanKita" awankita: --create-empty-src-dirs --resilient --recover --max-lock 2m --exclude ".upload-*" --log-file "%USERPROFILE%\awankita-sync.log"
