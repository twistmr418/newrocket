# The 3D view, the flight replay and the result maps

## What is solved and what is drawn

The path, attitude, speeds, temperatures, heat flux, stresses and bent shape
come from the simulation and the check. Smoke, flame, dust, cloth, cords and
the swinging of loose parts are drawn to look right; nothing reads numbers
from them. Where the solver has no result, the part is grey: the maps never
fill a gap with a guess.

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

## Films

Films are drawn frame by frame, so they are smooth however slow the computer
is, and saved as H.264 MP4. This needs a browser or system web view with video
encoding (WebCodecs); where it is missing, the app says so.

## Graphics settings

Settings > Graphics: Auto, Low, Medium, High, Ultra and Cinematic. Auto picks
from the graphics card's name and a short timing at start-up, then lowers the
resolution, and after that the level, when frames run slow. Cinematic draws
larger than the screen and is meant for pictures and films.
