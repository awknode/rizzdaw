# Mix Map · follow a sound

Start with [Afterglow Mix](../examples/afterglow/Afterglow-Mix.rizz.json).
Press **Space** to play the song, then open **Mix Map**. Start with the
Lead. You can trace its path to the final mix and a second path to Echo.
Mute Echo for a moment. The lead stays; only its repeats disappear.

![The Chords card selected while Afterglow plays](screenshots/mix-map.png)

**Find a sound.** Select its card, or use the list at the top of the
right panel. The highlighted lines show the signal path. A solid line is
the main sound, a dashed line is a copy and a dotted line is a cue. The
meters show where audio is flowing. **M** means Mute and **S** means Solo.

**Connect it.** Use the three named choices in the panel. Or drag the round
dot to a group, and the **+** dot to an effect. **Reset** returns the main
sound to Final mix. **Disconnect** removes a copy or cue. **Ctrl+Z** undoes
the last change. Use **Back** or **Esc** to return to the song and save.

**Make room.** Drag a card by its title to move it. Drag the background to
look around, use the wheel to zoom, or choose **Fit** to see the whole song.
**Auto-layout** puts the cards back in order. Moving cards doesn't change
the sound.

## Which connection do I want?

| What you want to hear | What to change | Try it in Afterglow |
|---|---|---|
| “Turn these parts up or down together.” | Put them in a **group**. Move the group's volume. | Drums and Bass go to Rhythm. |
| “Keep the sound, but add a little space.” | **Send a copy** to Room or Echo. Start with the copy quiet. | Chords feeds Small room. Lead feeds Echo. |
| “Let one sound stand out over another.” | Select the sound that should get quieter. Choose the other part as its **cue**. | Bass makes space for Drums. |
| “I want that change to happen by itself.” | Use **automation** to draw how the sound changes over time. | Chords gets louder during the first bar. |

### One control for several sounds

Press **+ Group**, select **Rename** and enter a name you'll recognize.
Choose **Apply**, then select each sound you want in the group and set
**Sound goes to** to the new name. Try **Voices**, **Drums**, or
**Backing**. A track has one main destination. If you hear the part twice,
look for a second path through a copy. To take a sound out of a group,
route its main output straight to the final mix again.

### Add space without losing the original

Press **+ Room** for short reflections or **+ Echo** for repeats every half beat.
Select the original track again and choose the new effect under **Also send a copy**.
At 120 BPM, the first repeat arrives a quarter of a second later. To give
several sounds the same space, use the same effect for each. The copy level
sets how much of one sound goes in; the effect's volume changes the result
for everyone. Lowering or muting a source also lowers its copy.

### Let the kick come through

Select **Bass** first. Choose **Drums** under **Make space for**. On each hit the bass dips
briefly, then comes back up. This is sometimes called *sidechain ducking*.
It doesn't add the drum sound to the bass track. Start at about 3 dB for a
subtle change or 6 dB to make it easier to hear. If the bass seems to pulse
too much, reduce the amount.

### Make a fade

Scroll the right panel to **Automation** and choose **Volume**. **Fade in**
replaces the line across the whole displayed time range. For a shorter fade,
click the graph to add points, drag to move them or right-click to delete.
Think of the line as a series of instructions: “start quiet here, reach
normal volume there.” Put the first level point at −24 dB and the next at
0 dB one bar later. The line follows the song, including when you loop.
The values are **relative** to the regular volume control: 0 dB means
leave it alone. On the pan line, zero means no extra change, negative goes
left and positive goes right.

### Bring in the high notes gradually

Select a track and choose **Automation → Filter → Open up**. Play from the
start. The track starts muffled and gets brighter. The numbers in Hz set
the *cutoff*: frequencies above it become quieter. **Close down** does the
opposite. **Clear** removes the filter entirely.

To brighten a chorus, add a point just before it and another at the start
of the chorus. Select each point and enter its tick and frequency, or drag
the second one higher. The vertical scale follows octaves: 200 to 400 Hz
takes the same distance as 2,000 to 4,000 Hz. The same points are editable
as the `cutoff` lane in an [action recipe](agent-guide.md).

## If something sounds wrong

- **A whole set of sounds disappeared:** check the mute and volume of the
  group they all pass through. Check which tracks are soloed, too.
- **A connection is refused:** follow the path back from the destination.
  A route cannot feed itself, even through another group or a cue.
- **You can't remove a group:** select each card feeding the group and
  reset its output or disconnect its copy first. Check for cues too.
- **The final mix is too loud:** turn down the loudest sources or their
  group together. Adding several copies can raise the combined level.
- **The end of an echo is cut off in an export:** render extra bars. For
  this four-bar song, use `--range 5` with the CLI to include a fifth bar.

Use **Save As** to keep an editable version. Use **Export WAV** to share
the sound. For the signal model and checks, see [design notes](mix-map-design.md).
