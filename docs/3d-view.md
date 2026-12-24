# The 3D view, the flight replay and the result maps

## What is solved and what is drawn

The path, attitude, speeds, temperatures, heat flux, stresses and bent shape
come from the simulation and the check. Smoke, flame, dust, cloth, cords and
the swinging of loose parts are drawn to look right; nothing reads numbers
from them. The clouds and the parked cars are scenery too. Where the solver has no result, the part is grey: the maps never
fill a gap with a guess.

- Result colours are lit like a plain white rocket wearing the colour scale: the
  hue is the result, light and dark are only the sun and the shape. Read values
  from the tags, a probe or the scale.
- Loads are worked out from lift-off to apogee. After apogee the stress map is grey.
- **Strength used** is grey on parts with no strength on record.
- The bent shape can be drawn true to size or enlarged; the factor is always on the button.

## Tools and keys

| Key | Tool |
|---|---|
| F | Frame the rocket or the selected part |
| E | Take the rocket apart, with part names |
| I | Show only the selected part |
| G | See through the outer parts |
| X | Cut open, with a cut that turns |
| P | Probe: click the rocket to read a value, with its history |
| S | Studio lighting |
| L | Flight path line |
| K | Save a picture |
| R | Make a film of the flight |
| Tab | Hide the panels |

**Look, Heat, Stress** and **Verdict** switch during a flight without moving
the time, the camera or the selected part. The scale has bands, contour lines
and the solver's own grid as overlays, and marks the highest and lowest points.

## The launch site

The ground and the mountains are the real Black Rock Desert, Nevada, 68 km
across: heights from AWS Terrain Tiles (USGS 3DEP and SRTM), colours from
Sentinel-2 (contains modified Copernicus Sentinel data 2026). The launch
altitude, wind and air come from the Launch site panel, not from this picture.
A new rocket is shown soon after sunrise; the time of day is in the same panel.

## Films

Films are drawn frame by frame, so they are smooth however slow the computer
is, and saved as H.264 MP4. This needs a browser or system web view with video
encoding (WebCodecs); where it is missing, the app says so.

## Graphics settings

Settings > Graphics: Auto, Low, Medium, High, Ultra and Cinematic. Auto picks
from the graphics card's name and a short timing at start-up, then lowers the
resolution, and after that the level, when frames run slow. Cinematic draws
larger than the screen and is meant for pictures and films. **Show frame rate**
in the same place puts the frames drawn each second, the lowest so far in this
replay and the level in use on the flight view.
