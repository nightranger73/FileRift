!ifndef VERSION
  !define VERSION "0.2.2"
!endif

Name "FileRift ${VERSION}"
OutFile "FileRift-${VERSION}-setup.exe"
InstallDir "$LOCALAPPDATA\FileRift"
RequestExecutionLevel user

Page directory
Page instfiles

Section "Install"
  SetOutPath "$INSTDIR"
  File "..\..\target\release\filerift.exe"
  File "..\..\assets\filerift.ico"
  File "..\..\LICENSE"

  CreateDirectory "$SMPROGRAMS\FileRift"
  CreateShortcut "$SMPROGRAMS\FileRift\FileRift.lnk" "$INSTDIR\filerift.exe" "" "$INSTDIR\filerift.ico"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\FileRift\FileRift.lnk"
  RMDir "$SMPROGRAMS\FileRift"
  Delete "$INSTDIR\filerift.exe"
  Delete "$INSTDIR\filerift.ico"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
