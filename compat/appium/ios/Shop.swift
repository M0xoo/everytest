import UIKit

/// What happened in the app, for a test that asks neither of the servers: one line each, in a file that the Mac can read.
func note(_ line: String) {
    let file = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("events")
    let old = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
    try? (old + line + "\n").write(to: file, atomically: true, encoding: .utf8)
}

@main
final class Shop: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    private var keyboard = "no keyboard"

    func application(_: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        note("started")
        for (name, event) in [("keyboard", UIResponder.keyboardDidShowNotification), ("no keyboard", UIResponder.keyboardDidHideNotification)] {
            NotificationCenter.default.addObserver(forName: event, object: nil, queue: .main) { [self] _ in
                // iOS tells it again when the keyboard only changes its height, sooner or later with any tool.
                if keyboard != name { note(name) }
                keyboard = name
            }
        }
        window = UIWindow(frame: UIScreen.main.bounds)
        window?.rootViewController = Main()
        window?.makeKeyAndVisible()
        return true
    }

    func applicationDidBecomeActive(_: UIApplication) { note("in front") }
    func applicationDidEnterBackground(_: UIApplication) { note("behind") }
}

final class Main: UIViewController, UITableViewDataSource, UITableViewDelegate, UITextFieldDelegate {
    private let count = UILabel()
    private let item = UITextField()
    private let secret = UITextField()
    private let urgent = UISwitch()
    private let list = UITableView()
    private var added = 0

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        count.text = "Nothing added"
        count.accessibilityIdentifier = "count"
        field(item, "item", "What to buy")
        field(secret, "secret", "Password")
        secret.isSecureTextEntry = true
        urgent.accessibilityIdentifier = "urgent"
        urgent.accessibilityLabel = "Urgent"
        urgent.addAction(UIAction { [urgent] _ in note("urgent \(urgent.isOn)") }, for: .valueChanged)
        let add = button("Add", "add") { [self] in
            added += 1
            count.text = "\(added) added"
            note("add \(item.text ?? "")")
        }
        let off = button("Not now", "off") { note("off") }
        off.isEnabled = false
        let plain = button("Without an identifier", nil) { note("plain") }
        list.dataSource = self
        list.delegate = self
        list.accessibilityIdentifier = "list"
        list.rowHeight = 44
        let all = UIStackView(arrangedSubviews: [count, item, secret, urgent, add, off, plain, list])
        all.axis = .vertical
        all.alignment = .fill
        all.spacing = 8
        all.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(all)
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            all.topAnchor.constraint(equalTo: safe.topAnchor),
            all.bottomAnchor.constraint(equalTo: safe.bottomAnchor),
            all.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 16),
            all.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
        ])
    }

    private func field(_ field: UITextField, _ name: String, _ hint: String) {
        field.accessibilityIdentifier = name
        field.placeholder = hint
        field.borderStyle = .roundedRect
        field.autocorrectionType = .no
        field.autocapitalizationType = .none
        field.delegate = self
        field.addAction(UIAction { _ in note("\(name) is \(field.text ?? "")") }, for: .editingChanged)
    }

    private func button(_ title: String, _ name: String?, _ does: @escaping () -> Void) -> UIButton {
        let button = UIButton(type: .system, primaryAction: UIAction(title: title) { _ in does() })
        button.accessibilityIdentifier = name
        return button
    }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
        note("return in \(field.accessibilityIdentifier ?? "")")
        return true
    }

    func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { 40 }

    func tableView(_: UITableView, cellForRowAt place: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        cell.textLabel?.text = "Item \(place.row + 1)"
        return cell
    }

    func tableView(_: UITableView, didSelectRowAt place: IndexPath) { note("item \(place.row + 1)") }

    func scrollViewDidEndDecelerating(_ view: UIScrollView) { note("rests at \(Int(view.contentOffset.y))") }
}
