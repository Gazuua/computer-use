# PC의 작은 글자를 읽는 시험에 쓰는 그림. pwsh tools/pics/pc.ps1
Add-Type -AssemblyName System.Drawing
$words = '받는 분','김철수','이체금액','50,000원','수수료','500원','이체하기','뒤로','보내는 분','이영희','입금계좌','111-22-333333','잔액','최근 거래 내역이 없습니다','가져오기','저장','취소','확인','설정','파일 열기','다음 단계로','주문하기','결제수단','신용카드','배송지 변경','총 결제금액','1,284,900원','2026-12-24','도움말','로그아웃','박지민','최유진','환경 설정','새로 만들기','삭제','인쇄'
$b = New-Object Drawing.Bitmap 720, 420; $b.SetResolution(96, 96)
$g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::White); $g.TextRenderingHint = 'AntiAliasGridFit'
$f = New-Object Drawing.Font 'Segoe UI', 9
for ($i = 0; $i -lt $words.Count; $i++) {
  $x = 30 + ($i % 4) * 170; $y = 20 + [Math]::Floor($i / 4) * 42; $ink = [Drawing.Brushes]::Black
  if ($i % 3 -eq 2) { $g.FillRectangle([Drawing.Brushes]::RoyalBlue, $x - 12, $y - 7, 160, 32); $ink = [Drawing.Brushes]::White }
  $g.DrawString($words[$i], $f, $ink, $x, $y)
}
$g.Dispose(); $b.Save("$PSScriptRoot/pc.png")
