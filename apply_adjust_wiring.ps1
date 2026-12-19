# Wires Settings.adjust into the preview, thumbnails, Export and Render.
# Run from the awm\awm folder:
#   powershell -ExecutionPolicy Bypass -File .\apply_adjust_wiring.ps1
# Each edit must match exactly once, otherwise it is skipped and reported.
# A one-time backup (file.rs.bak) is made next to every edited file.

$utf8 = New-Object System.Text.UTF8Encoding($false)

$edits = @(
  # --- app.rs: pass the adjustments into the preview params ---
  @{ f = 'src\app.rs';
     o = 'text_px: s.text_px, text_wrap: s.text_wrap }';
     n = 'text_px: s.text_px, text_wrap: s.text_wrap, adjust: s.adjust }' },

  # --- worker.rs: new field, preview + thumbnails use the adjusted converter ---
  @{ f = 'src\worker.rs';
     o = 'pub text_px: f32, pub text_wrap: u32 }';
     n = 'pub text_px: f32, pub text_wrap: u32, pub adjust: crate::settings::Adjust }' },
  @{ f = 'src\worker.rs';
     o = 'convert::image_to_grid(decoded.as_ref().unwrap_or(src), p.width, p.charset, p.invert)';
     n = 'convert::image_to_grid_adj(decoded.as_ref().unwrap_or(src), p.width, p.charset, p.invert, &p.adjust)' },
  @{ f = 'src\worker.rs';
     o = 'convert::image_to_grid(src, p.width.min(THUMB_COLS), p.charset, p.invert)';
     n = 'convert::image_to_grid_adj(src, p.width.min(THUMB_COLS), p.charset, p.invert, &p.adjust)' },
  @{ f = 'src\worker.rs';
     o = 'text_px: 64.0, text_wrap: 1200 };';
     n = 'text_px: 64.0, text_wrap: 1200, adjust: crate::settings::Adjust::default() };' },

  # --- export.rs: Export and Render use the adjusted converter ---
  @{ f = 'src\export.rs';
     o = 'use crate::convert::{image_to_grid, AsciiGrid};';
     n = 'use crate::convert::{image_to_grid_adj, AsciiGrid};' },
  @{ f = 'src\export.rs';
     o = 'image_to_grid(src, s.width, s.charset, s.invert)';
     n = 'image_to_grid_adj(src, s.width, s.charset, s.invert, &s.adjust)' },
  @{ f = 'src\export.rs';
     o = 'Ok(image_to_grid(&img, s.width, s.charset, s.invert))';
     n = 'Ok(image_to_grid_adj(&img, s.width, s.charset, s.invert, &s.adjust))' }
)

$failed = 0
foreach ($e in $edits) {
  $path = Join-Path (Get-Location) $e.f
  if (-not (Test-Path $path)) { Write-Host "MISSING FILE: $($e.f)" -ForegroundColor Red; $failed++; continue }
  $text  = [System.IO.File]::ReadAllText($path, $utf8)
  $count = ([regex]::Matches($text, [regex]::Escape($e.o))).Count
  if ($count -ne 1) {
    Write-Host "SKIPPED ($count matches) in $($e.f): $($e.o)" -ForegroundColor Red
    $failed++
    continue
  }
  if (-not (Test-Path "$path.bak")) { Copy-Item $path "$path.bak" }
  [System.IO.File]::WriteAllText($path, $text.Replace($e.o, $e.n), $utf8)
  Write-Host "ok  $($e.f)" -ForegroundColor Green
}

if ($failed -eq 0) { Write-Host "`nAll edits applied. Now run: cargo run" -ForegroundColor Green }
else { Write-Host "`n$failed edit(s) not applied. Send me the red lines above." -ForegroundColor Yellow }
