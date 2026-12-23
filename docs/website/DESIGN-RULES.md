# Philip's design rules

These are the rules Philip uses for anything with a look: web pages, slides, flyers. Claude should read them before changing the site.

The idea behind all of it: an AI with no brand reaches for the same defaults every time. Enough of those defaults on one page and people clock it as generated before they read a word.

## The tells

| Tell | Where it shows up | Do this instead |
|---|---|---|
| Inter, Geist or Space Grotesk for everything | Both. Inter is the single most cited tell. | One family with character. |
| Gradients, glow blobs, radial orbs | Both | Flat fields of color |
| Gradient scrims melting a photo into the background | Both | Photos with hard edges, no rounded corners |
| Drop shadows on everything | Both | No shadows. Flat. |
| Liquid glass or frosted panels | Both | A solid block of color |
| Purple and black, neon, or flat basic pastels | Both | A small palette tied to the brand. |
| Pure white background | Web | A tinted ground |
| Rainbow coloring across sections | Both | One accent color, used only where it matters |
| Numbered cards (01, 02, 03) with a 1px border | Both | Big plain statements. The part that matters goes in the accent color. |
| Three feature cards in a row | Both | Pick a layout from the content (table below) |
| Bento grids | Both | Same |
| Outlined pill chips around a phrase | Both | Plain text, or the accent color |
| A tiny caps label with a section number over every title | Decks | A short label only where it says something |
| One layout repeated on every slide | Decks | At least eight layout families, no two neighbors alike |
| Headlines anchored to the bottom of an empty box | Decks | Everything hangs from one top line and stacks down |
| Checkmark bullets, emoji as icons, sparkle icons | Both | No bullets on statements. No emoji as decoration. |
| A thin colored stripe on the edge of every card | Both | No stripe |
| Loose icons next to headings | Both | Drop them, or draw one real object |
| A fake terminal window as decoration | Web | Show the real product |
| Soft big corner radius on everything | Both | Square corners |
| Animated arrows, hover effects on every element | Web | Motion only where it tells you something changed |
| Em dashes and negative parallelism in the copy | Both | Plain sentences, the way you would say it out loud |
| Charts that encode nothing, like a grid of identical squares | Both | Every graphic encodes something real |
| A stock photo beside a list | Both | Use a photo only if it shows the actual thing |

## Web only

These never come up on a slide, but they sink a page.

| Tell | Do this instead |
|---|---|
| Three pricing tiers by default | Only as many tiers as really exist |
| Fake or placeholder testimonials | Real quotes or none |
| No real product demo or screenshot | Show the real thing working |
| No loading state while data loads | A skeleton or a progress line |
| No terms of service or privacy policy on a page that collects anything | Add them |

## What to draw instead

**Every slide or section needs one drawn object that makes the point even with the words covered up.** A heading over sentences is a text dump.

| What you're saying | Draw it as |
|---|---|
| A number | The number huge, plus a row of identical marks (70% as 7 of 10 squares) |
| A deadline | A countdown strip of day squares |
| A yes or no condition | Two boxes, one ticked |
| A list of things to buy | An inventory: mark, count, noun |
| A multi-step project | A segmented track, finished steps in the accent color |
| A choice for the room | Two flat fields side by side |
| Something that repeats | A repeated mark with the latest one lit |
| Handing something over | The object and the thing that opens it (a phone and a key) |

Graphics are drawn from rectangles, circles and triangles at 90 and 45 degree angles, so the whole set reads as one family.

## The designers these rules come from

Each one gives a move you can use. When a slide or page feels off, find the matching name and steal the move.

| Designer | The move |
|---|---|
| Allan Peters (former Target creative director, "Logos That Last") | One idea per piece. The fewest elements that carry it. Negative space. Shapes built on a grid of circles and squares. |
| Saul Bass | Reduce the idea to one simple shape, and make it a metaphor, not a literal picture |
| Chermayeff & Geismar | Start from the information you need to get across, then let the structure express it. Design is the answer to a problem, never a style. |
| Otl Aicher (Munich 1972 Olympic pictograms) | Every mark is built on one grid, using only 90 and 45 degree angles, so a whole set reads as one family |
| Otto Neurath (Isotype) | Count with repeated identical marks |
| Ladislav Sutnar | Dense information gets navigated with grids, tabs, icons and symbols |
| Josef Müller-Brockmann | A grid builds timeless work from very few elements. Pure text can be the design if it's placed as a shape. |
| Massimo Vignelli | A few typefaces, a tight palette, discipline in every detail |
| Edward Tufte | Most ideas, least ink, smallest space. No chart junk. |
| Giorgia Lupi (Dear Data) | Data drawn as dots and shapes, tied back to the people it stands for |
| Nancy Duarte | The glance test: a slide reads in 3 seconds, like a billboard |
| Richard Mayer (multimedia learning research) | Graphics that explain help people understand. Decorative ones raise liking but can lower understanding. |
| Leon Lin (Taste Skill) | A ban list of AI design defaults |

## Motion

Motion should show what just happened. If it doesn't, cut it.

- Springs over fixed timings, and let people interrupt them.
- Lists come in about 50 ms apart.
- Things grow from the button that opened them.
- Buttons squash a little when pressed.
- Answer every click in under 400 ms. If the real work takes longer, show progress.
- Shake on an error. Save the big payoff for the end of a task.
- Make one thing on the screen different, and make it the thing that matters.
- Always offer a way to stop the motion, and respect the computer's reduced motion setting.

## Flyers and posters

Flat fields are for pages and slides. A flyer should be a work of art: a real photo cut out over a giant title, something in front of it, texture, small detailed type, and one hot color that's the loudest thing on the page. Art doesn't mean dark. Pick one style and stick to it. Nothing stuck on top of people's faces.

## Where the My HQ site breaks these on purpose

- **Gradients.** Philip asked for them here. They sit behind the ASCII art.
- **Two accents.** The rule is one. Philip asked for a second, so the teal blue has fixed jobs (see HOW-IT-WAS-MADE.md).
- **Rounded corners.** Small ones, 4 to 6 px, to match the app.
- **ASCII art.** Most shapes match their section: a phone, a lock, a floppy disk.

## Check before you ship

1. **Count the tells** from the first table. One or two can be a choice. Five or more means the look needs to be redone.
2. **Cover the text.** If the slide or section still says something, it's done.
3. **Glance test.** It should read in three seconds, like a billboard.
4. **Look at the real render**: PowerPoint for decks, a real browser at 1280px and 400px for pages.

## Words used here

- **Bento grid**: boxes of different sizes tiled together like a bento lunch box. Every AI landing page has one.
- **Liquid glass**: see-through, blurred panels that look like frosted glass.
- **Scrim**: a gradient laid over a photo so text sits on it. The tell is when it melts the photo into the background.
- **Isotype**: counting with a row of identical little marks instead of a bar chart.
- **Eyebrow**: the small label above a headline.
- **Skeleton loader**: grey placeholder shapes that show where content will appear while it loads.
- **Swiss International Style**: the 1950s Swiss poster school behind most of this. One type family, flush left, huge size contrast, flat color, a grid.

Sources: the designers above, Leon Lin's Taste Skill, and the @aj.on.ai list of vibecoded tells on Instagram.
