// Exercise pictures for the Fitness pane: real photos (start + finish position) bundled in src/ex-img,
// no network. Photos: free-exercise-db by yuhonas (public domain, github.com/yuhonas/free-exercise-db).
// Hollow hold: wger.de exercise 297, CC BY-SA 4.0. Generated from a name -> image map; credits in
// src/ex-img/CREDITS.md. window.HQDiagrams.has(name) / .html(name) / .names(), names are program
// library names, case-insensitive. Exercises with no honest match (Copenhagen, front lever, sprints,
// neck circumduction...) have no entry, so the pane shows no Diagram button for them.
(function () {
  const IMG = {
 "Alternate_Leg_Diagonal_Bound": {
  "imgs": [
   "ex-img/alternate-leg-diagonal-bound-0.jpg",
   "ex-img/alternate-leg-diagonal-bound-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Alternating_Kettlebell_Press": {
  "imgs": [
   "ex-img/alternating-kettlebell-press-0.jpg",
   "ex-img/alternating-kettlebell-press-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Ball_Leg_Curl": {
  "imgs": [
   "ex-img/ball-leg-curl-0.jpg",
   "ex-img/ball-leg-curl-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Barbell_Ab_Rollout": {
  "imgs": [
   "ex-img/barbell-ab-rollout-0.jpg",
   "ex-img/barbell-ab-rollout-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Barbell_Bench_Press_-_Medium_Grip": {
  "imgs": [
   "ex-img/barbell-bench-press---medium-grip-0.jpg",
   "ex-img/barbell-bench-press---medium-grip-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Barbell_Full_Squat": {
  "imgs": [
   "ex-img/barbell-full-squat-0.jpg",
   "ex-img/barbell-full-squat-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Barbell_Side_Split_Squat": {
  "imgs": [
   "ex-img/barbell-side-split-squat-0.jpg",
   "ex-img/barbell-side-split-squat-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Bodyweight_Squat": {
  "imgs": [
   "ex-img/bodyweight-squat-0.jpg",
   "ex-img/bodyweight-squat-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Butt_Lift_Bridge": {
  "imgs": [
   "ex-img/butt-lift-bridge-0.jpg",
   "ex-img/butt-lift-bridge-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Chin-Up": {
  "imgs": [
   "ex-img/chin-up-0.jpg",
   "ex-img/chin-up-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Clean_Pull": {
  "imgs": [
   "ex-img/clean-pull-0.jpg",
   "ex-img/clean-pull-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Clean_Shrug": {
  "imgs": [
   "ex-img/clean-shrug-0.jpg",
   "ex-img/clean-shrug-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Dead_Bug": {
  "imgs": [
   "ex-img/dead-bug-0.jpg",
   "ex-img/dead-bug-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Dumbbell_Incline_Row": {
  "imgs": [
   "ex-img/dumbbell-incline-row-0.jpg",
   "ex-img/dumbbell-incline-row-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Dumbbell_Rear_Lunge": {
  "imgs": [
   "ex-img/dumbbell-rear-lunge-0.jpg",
   "ex-img/dumbbell-rear-lunge-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Dumbbell_Step_Ups": {
  "imgs": [
   "ex-img/dumbbell-step-ups-0.jpg",
   "ex-img/dumbbell-step-ups-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "External_Rotation_with_Band": {
  "imgs": [
   "ex-img/external-rotation-with-band-0.jpg",
   "ex-img/external-rotation-with-band-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Face_Pull": {
  "imgs": [
   "ex-img/face-pull-0.jpg",
   "ex-img/face-pull-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Farmers_Walk": {
  "imgs": [
   "ex-img/farmers-walk-0.jpg",
   "ex-img/farmers-walk-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Fast_Skipping": {
  "imgs": [
   "ex-img/fast-skipping-0.jpg",
   "ex-img/fast-skipping-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Freehand_Jump_Squat": {
  "imgs": [
   "ex-img/freehand-jump-squat-0.jpg",
   "ex-img/freehand-jump-squat-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Front_Box_Jump": {
  "imgs": [
   "ex-img/front-box-jump-0.jpg",
   "ex-img/front-box-jump-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Hang_Clean": {
  "imgs": [
   "ex-img/hang-clean-0.jpg",
   "ex-img/hang-clean-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Hanging_Leg_Raise": {
  "imgs": [
   "ex-img/hanging-leg-raise-0.jpg",
   "ex-img/hanging-leg-raise-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Hanging_Pike": {
  "imgs": [
   "ex-img/hanging-pike-0.jpg",
   "ex-img/hanging-pike-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Hyperextensions_Back_Extensions": {
  "imgs": [
   "ex-img/hyperextensions-back-extensions-0.jpg",
   "ex-img/hyperextensions-back-extensions-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Inverted_Row": {
  "imgs": [
   "ex-img/inverted-row-0.jpg",
   "ex-img/inverted-row-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Inverted_Row_with_Straps": {
  "imgs": [
   "ex-img/inverted-row-with-straps-0.jpg",
   "ex-img/inverted-row-with-straps-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Isometric_Neck_Exercise_-_Front_And_Back": {
  "imgs": [
   "ex-img/isometric-neck-exercise---front-and-back-0.jpg",
   "ex-img/isometric-neck-exercise---front-and-back-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Isometric_Neck_Exercise_-_Sides": {
  "imgs": [
   "ex-img/isometric-neck-exercise---sides-0.jpg",
   "ex-img/isometric-neck-exercise---sides-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Kettlebell_One-Legged_Deadlift": {
  "imgs": [
   "ex-img/kettlebell-one-legged-deadlift-0.jpg",
   "ex-img/kettlebell-one-legged-deadlift-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Landmine_180s": {
  "imgs": [
   "ex-img/landmine-180s-0.jpg",
   "ex-img/landmine-180s-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Landmine_Linear_Jammer": {
  "imgs": [
   "ex-img/landmine-linear-jammer-0.jpg",
   "ex-img/landmine-linear-jammer-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Lateral_Bound": {
  "imgs": [
   "ex-img/lateral-bound-0.jpg",
   "ex-img/lateral-bound-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Linear_Depth_Jump": {
  "imgs": [
   "ex-img/linear-depth-jump-0.jpg",
   "ex-img/linear-depth-jump-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Lying_Leg_Curls": {
  "imgs": [
   "ex-img/lying-leg-curls-0.jpg",
   "ex-img/lying-leg-curls-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Lying_Rear_Delt_Raise": {
  "imgs": [
   "ex-img/lying-rear-delt-raise-0.jpg",
   "ex-img/lying-rear-delt-raise-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Medicine_Ball_Chest_Pass": {
  "imgs": [
   "ex-img/medicine-ball-chest-pass-0.jpg",
   "ex-img/medicine-ball-chest-pass-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Medicine_Ball_Full_Twist": {
  "imgs": [
   "ex-img/medicine-ball-full-twist-0.jpg",
   "ex-img/medicine-ball-full-twist-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Medicine_Ball_Scoop_Throw": {
  "imgs": [
   "ex-img/medicine-ball-scoop-throw-0.jpg",
   "ex-img/medicine-ball-scoop-throw-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Natural_Glute_Ham_Raise": {
  "imgs": [
   "ex-img/natural-glute-ham-raise-0.jpg",
   "ex-img/natural-glute-ham-raise-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "One-Arm_Kettlebell_Snatch": {
  "imgs": [
   "ex-img/one-arm-kettlebell-snatch-0.jpg",
   "ex-img/one-arm-kettlebell-snatch-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "One-Arm_Kettlebell_Split_Snatch": {
  "imgs": [
   "ex-img/one-arm-kettlebell-split-snatch-0.jpg",
   "ex-img/one-arm-kettlebell-split-snatch-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "One-Arm_Kettlebell_Swings": {
  "imgs": [
   "ex-img/one-arm-kettlebell-swings-0.jpg",
   "ex-img/one-arm-kettlebell-swings-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Overhead_Slam": {
  "imgs": [
   "ex-img/overhead-slam-0.jpg",
   "ex-img/overhead-slam-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Pallof_Press": {
  "imgs": [
   "ex-img/pallof-press-0.jpg",
   "ex-img/pallof-press-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Pallof_Press_With_Rotation": {
  "imgs": [
   "ex-img/pallof-press-with-rotation-0.jpg",
   "ex-img/pallof-press-with-rotation-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Palms-Down_Wrist_Curl_Over_A_Bench": {
  "imgs": [
   "ex-img/palms-down-wrist-curl-over-a-bench-0.jpg",
   "ex-img/palms-down-wrist-curl-over-a-bench-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Plank": {
  "imgs": [
   "ex-img/plank-0.jpg",
   "ex-img/plank-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Plyo_Push-up": {
  "imgs": [
   "ex-img/plyo-push-up-0.jpg",
   "ex-img/plyo-push-up-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Power_Jerk": {
  "imgs": [
   "ex-img/power-jerk-0.jpg",
   "ex-img/power-jerk-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Pullups": {
  "imgs": [
   "ex-img/pullups-0.jpg",
   "ex-img/pullups-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Push_Press": {
  "imgs": [
   "ex-img/push-press-0.jpg",
   "ex-img/push-press-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Pushups": {
  "imgs": [
   "ex-img/pushups-0.jpg",
   "ex-img/pushups-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Romanian_Deadlift": {
  "imgs": [
   "ex-img/romanian-deadlift-0.jpg",
   "ex-img/romanian-deadlift-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Rope_Jumping": {
  "imgs": [
   "ex-img/rope-jumping-0.jpg",
   "ex-img/rope-jumping-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Russian_Twist": {
  "imgs": [
   "ex-img/russian-twist-0.jpg",
   "ex-img/russian-twist-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Scapular_Pull-Up": {
  "imgs": [
   "ex-img/scapular-pull-up-0.jpg",
   "ex-img/scapular-pull-up-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Seated_Head_Harness_Neck_Resistance": {
  "imgs": [
   "ex-img/seated-head-harness-neck-resistance-0.jpg",
   "ex-img/seated-head-harness-neck-resistance-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Side_Bridge": {
  "imgs": [
   "ex-img/side-bridge-0.jpg",
   "ex-img/side-bridge-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Side_To_Side_Chins": {
  "imgs": [
   "ex-img/side-to-side-chins-0.jpg",
   "ex-img/side-to-side-chins-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Single-Cone_Sprint_Drill": {
  "imgs": [
   "ex-img/single-cone-sprint-drill-0.jpg",
   "ex-img/single-cone-sprint-drill-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Single-Leg_High_Box_Squat": {
  "imgs": [
   "ex-img/single-leg-high-box-squat-0.jpg",
   "ex-img/single-leg-high-box-squat-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Single-Leg_Hop_Progression": {
  "imgs": [
   "ex-img/single-leg-hop-progression-0.jpg",
   "ex-img/single-leg-hop-progression-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Single_Leg_Glute_Bridge": {
  "imgs": [
   "ex-img/single-leg-glute-bridge-0.jpg",
   "ex-img/single-leg-glute-bridge-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Sled_Push": {
  "imgs": [
   "ex-img/sled-push-0.jpg",
   "ex-img/sled-push-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Speed_Squats": {
  "imgs": [
   "ex-img/speed-squats-0.jpg",
   "ex-img/speed-squats-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Split_Jerk": {
  "imgs": [
   "ex-img/split-jerk-0.jpg",
   "ex-img/split-jerk-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Split_Squat_with_Dumbbells": {
  "imgs": [
   "ex-img/split-squat-with-dumbbells-0.jpg",
   "ex-img/split-squat-with-dumbbells-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Standing_Cable_Chest_Press": {
  "imgs": [
   "ex-img/standing-cable-chest-press-0.jpg",
   "ex-img/standing-cable-chest-press-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Standing_Cable_Wood_Chop": {
  "imgs": [
   "ex-img/standing-cable-wood-chop-0.jpg",
   "ex-img/standing-cable-wood-chop-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Standing_Long_Jump": {
  "imgs": [
   "ex-img/standing-long-jump-0.jpg",
   "ex-img/standing-long-jump-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Standing_Military_Press": {
  "imgs": [
   "ex-img/standing-military-press-0.jpg",
   "ex-img/standing-military-press-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Supine_Two-Arm_Overhead_Throw": {
  "imgs": [
   "ex-img/supine-two-arm-overhead-throw-0.jpg",
   "ex-img/supine-two-arm-overhead-throw-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Suspended_Row": {
  "imgs": [
   "ex-img/suspended-row-0.jpg",
   "ex-img/suspended-row-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Trap_Bar_Deadlift": {
  "imgs": [
   "ex-img/trap-bar-deadlift-0.jpg",
   "ex-img/trap-bar-deadlift-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "V-Bar_Pulldown": {
  "imgs": [
   "ex-img/v-bar-pulldown-0.jpg",
   "ex-img/v-bar-pulldown-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "Weighted_Jump_Squat": {
  "imgs": [
   "ex-img/weighted-jump-squat-0.jpg",
   "ex-img/weighted-jump-squat-1.jpg"
  ],
  "caps": [
   "Start",
   "Finish"
  ],
  "src": "free-exercise-db (public domain)"
 },
 "hollow": {
  "imgs": [
   "ex-img/hollow-hold.jpg"
  ],
  "caps": [
   "Hold the shape on the right"
  ],
  "src": "wger.de, CC BY-SA 4.0"
 }
};
  const ALIAS = {
 "4-way isometric neck holds (partner or hand resistance), 3 x 10 s each direction": "Isometric_Neck_Exercise_-_Front_And_Back",
 "45-degree then 90-degree cutting drill": "Single-Cone_Sprint_Drill",
 "ab wheel / barbell rollout": "Barbell_Ab_Rollout",
 "archer pull-up / typewriter": "Side_To_Side_Chins",
 "back extension / 45-degree hip extension": "Hyperextensions_Back_Extensions",
 "back squat": "Barbell_Full_Squat",
 "band or cable external rotation at 0 and 90 degrees": "External_Rotation_with_Band",
 "band/cable isometric neck press-outs": "Isometric_Neck_Exercise_-_Sides",
 "barbell bench": "Barbell_Bench_Press_-_Medium_Grip",
 "barbell squat jump on a rack": "Weighted_Jump_Squat",
 "bench throw / plyo push-up": "Plyo_Push-up",
 "body saw / long-lever plank": "Plank",
 "bodyweight cmj and box jump": "Front_Box_Jump",
 "bottoms-up kb press": "Alternating_Kettlebell_Press",
 "bounds": "Alternate_Leg_Diagonal_Bound",
 "box jump": "Front_Box_Jump",
 "box jump or depth jump": "Front_Box_Jump",
 "bridge": "Butt_Lift_Bridge",
 "broad jump": "Standing_Long_Jump",
 "bulgarian split squat": "Split_Squat_with_Dumbbells",
 "cable/band rotational chop": "Standing_Cable_Wood_Chop",
 "chest-supported row": "Dumbbell_Incline_Row",
 "clean pull / mid-thigh pull": "Clean_Pull",
 "countermovement jump / box jump": "Front_Box_Jump",
 "countermovement jump to stick": "Freehand_Jump_Squat",
 "countermovement shrug / hang clean pull": "Clean_Shrug",
 "dead bug": "Dead_Bug",
 "dead bug with band/weight": "Dead_Bug",
 "drop jump": "Linear_Depth_Jump",
 "eccentric pull-up": "Pullups",
 "explosive pull-up": "Pullups",
 "explosive/chest-to-bar pull-up or plyometric pull": "Pullups",
 "face pull + external rotation": "Face_Pull",
 "face pull / band pull-apart / reverse fly": "Face_Pull",
 "flywheel leg curl": "Lying_Leg_Curls",
 "half-kneeling pallof with rotation-to-press": "Pallof_Press_With_Rotation",
 "half-squat speed reps": "Speed_Squats",
 "hamstring bridge walkout / isometric bridge hold": "Single_Leg_Glute_Bridge",
 "hang high pull": "Clean_Pull",
 "hang high-pull / trap bar high pull": "Clean_Pull",
 "hang power clean": "Hang_Clean",
 "hanging knee raise to hollow": "Hanging_Leg_Raise",
 "hanging l-sit / toes to bar": "Hanging_Pike",
 "hanging leg raise (strict, no swing)": "Hanging_Leg_Raise",
 "hollow-body hold": "hollow",
 "isometric lock-off holds at 90 and 120 degrees": "Chin-Up",
 "jump rope": "Rope_Jumping",
 "jump shrug": "Clean_Shrug",
 "jump squat": "Freehand_Jump_Squat",
 "kettlebell snatch": "One-Arm_Kettlebell_Snatch",
 "kettlebell swing": "One-Arm_Kettlebell_Swings",
 "landmine press": "Landmine_Linear_Jammer",
 "landmine punch throw": "Landmine_Linear_Jammer",
 "landmine push press": "Landmine_Linear_Jammer",
 "landmine rotation": "Landmine_180s",
 "landmine rotational clean / squat to press": "Landmine_180s",
 "lateral bound (stick the landing)": "Lateral_Bound",
 "lateral bound and stick": "Lateral_Bound",
 "lateral lunge / skater squat": "Barbell_Side_Split_Squat",
 "lateral sliding lunge": "Barbell_Side_Split_Squat",
 "lying/seated leg curl machine": "Lying_Leg_Curls",
 "med ball chest/overhead slam": "Overhead_Slam",
 "med ball punch throw (rotational chest pass)": "Medicine_Ball_Chest_Pass",
 "med ball rotational throw": "Medicine_Ball_Full_Twist",
 "medicine ball rotational throw, chest pass, slam": "Medicine_Ball_Chest_Pass",
 "neck flex/ext/lateral": "Isometric_Neck_Exercise_-_Front_And_Back",
 "neck harness flexion/extension": "Seated_Head_Harness_Neck_Resistance",
 "neutral-grip lat pulldown / heavy cable row": "V-Bar_Pulldown",
 "nordic hamstring curl": "Natural_Glute_Ham_Raise",
 "offset / towel / one-arm-assisted pull-up": "Pullups",
 "overhead press": "Standing_Military_Press",
 "pallof press": "Pallof_Press",
 "prone/side-lying y-t-w raises and shrugs": "Lying_Rear_Delt_Raise",
 "push jerk": "Power_Jerk",
 "push press": "Push_Press",
 "push-up variations": "Pushups",
 "razor curl": "Natural_Glute_Ham_Raise",
 "reactive neck bracing drill": "Isometric_Neck_Exercise_-_Sides",
 "rear-foot elevated split squat": "Split_Squat_with_Dumbbells",
 "resisted sled push/pull": "Sled_Push",
 "reverse lunge, slow eccentric": "Dumbbell_Rear_Lunge",
 "ring body-row to tuck-lever variations": "Inverted_Row_with_Straps",
 "ring row with reach / single-arm ring row": "Suspended_Row",
 "ring rows / inverted rows": "Inverted_Row",
 "romanian deadlift": "Romanian_Deadlift",
 "rotational med ball scoop/shot throw to wall": "Medicine_Ball_Scoop_Throw",
 "russian twist with med ball pass": "Russian_Twist",
 "scapular pull-ups and dead hang scap shrugs": "Scapular_Pull-Up",
 "side plank with row/reach": "Side_Bridge",
 "single-arm farmer/suitcase carry": "Farmers_Walk",
 "single-leg hop to stick": "Single-Leg_Hop_Progression",
 "single-leg rdl": "Kettlebell_One-Legged_Deadlift",
 "single-leg squat to box": "Single-Leg_High_Box_Squat",
 "sit-up with med ball wall throw": "Supine_Two-Arm_Overhead_Throw",
 "slider leg curl or nordic": "Natural_Glute_Ham_Raise",
 "slider/towel/swiss-ball leg curl": "Ball_Leg_Curl",
 "speed bench": "Barbell_Bench_Press_-_Medium_Grip",
 "split jerk": "Split_Jerk",
 "staggered-stance kb snatch": "One-Arm_Kettlebell_Split_Snatch",
 "standing cable/band punch": "Standing_Cable_Chest_Press",
 "step-up": "Dumbbell_Step_Ups",
 "suitcase carry": "Farmers_Walk",
 "trap bar deadlift": "Trap_Bar_Deadlift",
 "trap bar jump": "Weighted_Jump_Squat",
 "trap bar jump heavier": "Weighted_Jump_Squat",
 "trap-bar or bw eccentric squat catch": "Bodyweight_Squat",
 "wall drill / a-skips": "Fast_Skipping",
 "weighted pull-up": "Pullups",
 "weighted pull-up 3-5 reps": "Pullups",
 "weighted-rod/head-harness circumduction": "Seated_Head_Harness_Neck_Resistance",
 "wrist extensor and pronator work": "Palms-Down_Wrist_Curl_Over_A_Bench"
};
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const find = (name) => IMG[ALIAS[String(name || "").trim().toLowerCase()]] || null;
  window.HQDiagrams = {
    has: (name) => !!find(name),
    html(name) {
      const d = find(name);
      if (!d) return "";
      const figs = d.imgs.map((src, i) => `<figure class="dgfig${d.imgs.length === 1 ? " wide" : ""}"><img class="dgimg" src="${src}" alt="${esc(name)}: ${esc(d.caps[i] || "")}" loading="lazy" decoding="async"><figcaption>${esc(d.caps[i] || "")}</figcaption></figure>`).join("");
      return `<div class="dg"><div class="dgrow">${figs}</div><div class="dgsrc">${esc(d.src)}</div></div>`;
    },
    names: () => Object.keys(ALIAS),
  };
})();
