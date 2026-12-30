import AppKit

signal(SIGPIPE, SIG_IGN)  // ssh closing its end is an ordinary end of the link
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let link = Link()
let menu = StatusMenu(link: link)
link.start()
app.run()
