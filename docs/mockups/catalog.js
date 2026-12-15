// Current interactive routes shared by the local library and cutout.lol/demo.
const app = "ride-cockpit/horizon-app.html";
const ride = "ride-cockpit/horizon-drive.html";
const walkthrough = names => names.map(name => [name, app + "#app/" + name.toLowerCase()]);
const demoCollections = [
  ["Ride", "Compare vehicles, try the footpads or play a ride to watch power flow.", [
    ["Balance and Drive", ride + "#compare"], ["All six vehicles", ride + "#vehicles"],
    ["Pressure", ride + "#pressure"], ["Footpads", ride + "#pads"], ["Power flow", ride + "#power"],
    ["Warnings", ride + "#alerts"], ["Missing data", ride + "#gaps"], ["Stopped and charging", ride + "#idle"]
  ]],
  ["App", "Choose a vehicle, connect and explore the controls. Each phone runs independently.",
    walkthrough(["Explore","Connect","Map","Charging","Tune","Pack","Drivetrain","Controls","More","Lighting","Media","Phone","Captures","Reports","Recovery"])],
  ["Community", "Follow a task on one phone. Use the screen menu to restart an example.",
    walkthrough(["Social","People","Meetups","Invites","Calendar","Sharing","Groups","Clubs","Discover","Progress","Quests","Rewards","Reminders","Contribute","Reviews","Privacy"])],
  ["Watch", "Try the watch controls. To pair a watch on the phone, open App → Media.", [
    ["Apple Watch", "watch/index.html"]
  ]],
  ["Specialist flows", "Try adding a charging spot or sending a ride to a leaderboard.", [
    ["Charging · outlets and voting", "charging-spots/index.html?theme=dark"],
    ["Leaderboards · providers and submissions", "ride-competition/index.html?theme=dark"]
  ]],
  ["Alpha signup", "Try the signup form and its responses using sample details. Nothing is sent.", [
    ["Request an invite", "cutout-site/testflight.html?view=form"],
    ["Request received", "cutout-site/testflight.html?view=received"],
    ["Try again", "cutout-site/testflight.html?view=retry"],
  ]],
];
