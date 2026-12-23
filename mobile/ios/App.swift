// RustNav pour iPhone et iPad : onglets, favoris, historique, moteurs de recherche.
import UIKit
import WebKit

private let releases = "https://github.com/Tanox9090v2/RustNav/releases/latest"
private let engines: [(key: String, name: String, search: String)] = [
  ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
  ("google", "Google", "https://www.google.com/search?q="),
  ("bing", "Bing", "https://www.bing.com/search?q="),
  ("brave", "Brave Search", "https://search.brave.com/search?q="),
  ("qwant", "Qwant", "https://www.qwant.com/?q="),
]

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
  var window: UIWindow?

  func application(_ application: UIApplication,
                   didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.overrideUserInterfaceStyle = .dark
    window.rootViewController = BrowserController()
    window.makeKeyAndVisible()
    self.window = window
    return true
  }
}

struct Entry: Codable {
  let url: String
  let title: String
}

final class BrowserController: UIViewController, UITextFieldDelegate, WKNavigationDelegate, WKUIDelegate {
  private var tabs: [WKWebView] = []
  private var current = 0
  private let stage = UIView()
  private let address = UITextField()
  private let tabButton = UIButton(type: .system)
  private let menuButton = UIButton(type: .system)
  private let progress = UIProgressView(progressViewStyle: .bar)
  private var observation: NSKeyValueObservation?
  private let store = UserDefaults.standard

  private var visible: WKWebView { tabs[current] }
  private var engine: Int { max(0, min(engines.count - 1, store.integer(forKey: "engine"))) }
  private var homeFile: URL? { Bundle.main.url(forResource: "home", withExtension: "html") }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = UIColor(red: 18 / 255, green: 20 / 255, blue: 25 / 255, alpha: 1)
    buildUI()
    let saved = store.stringArray(forKey: "session") ?? []
    let index = store.integer(forKey: "current")
    for url in saved { newTab(URL(string: url)) }
    if tabs.isEmpty { newTab(nil) } else { show(max(0, min(index, tabs.count - 1))) }
  }

  private func buildUI() {
    let back = UIButton(type: .system)
    back.setTitle("\u{2039}", for: .normal)
    back.titleLabel?.font = .systemFont(ofSize: 30)
    back.accessibilityLabel = L("back")
    back.addTarget(self, action: #selector(goBack), for: .touchUpInside)

    address.placeholder = L("hint")
    address.borderStyle = .roundedRect
    address.keyboardType = .webSearch
    address.autocapitalizationType = .none
    address.autocorrectionType = .no
    address.clearButtonMode = .whileEditing
    address.returnKeyType = .go
    address.delegate = self

    tabButton.accessibilityLabel = L("tabs")
    tabButton.addTarget(self, action: #selector(showTabs), for: .touchUpInside)
    menuButton.setTitle("\u{22EF}", for: .normal)
    menuButton.titleLabel?.font = .systemFont(ofSize: 24)
    menuButton.accessibilityLabel = L("menu")
    menuButton.addTarget(self, action: #selector(showMenu), for: .touchUpInside)

    let bar = UIStackView(arrangedSubviews: [back, address, tabButton, menuButton])
    bar.spacing = 8
    bar.alignment = .center
    for button in [back, tabButton, menuButton] {
      button.tintColor = .white
      button.widthAnchor.constraint(equalToConstant: 34).isActive = true
    }

    for sub in [bar, progress, stage] {
      sub.translatesAutoresizingMaskIntoConstraints = false
      view.addSubview(sub)
    }
    let safe = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      bar.topAnchor.constraint(equalTo: safe.topAnchor, constant: 4),
      bar.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 8),
      bar.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
      bar.heightAnchor.constraint(equalToConstant: 40),
      progress.topAnchor.constraint(equalTo: bar.bottomAnchor, constant: 4),
      progress.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      progress.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      stage.topAnchor.constraint(equalTo: progress.bottomAnchor),
      stage.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
      stage.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
      stage.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
    ])
  }

  // MARK: onglets

  private func newTab(_ url: URL?) {
    let config = WKWebViewConfiguration()
    config.allowsInlineMediaPlayback = true
    let web = WKWebView(frame: .zero, configuration: config)
    web.navigationDelegate = self
    web.uiDelegate = self
    web.allowsBackForwardNavigationGestures = true
    tabs.append(web)
    if let url = url, isWeb(url) { web.load(URLRequest(url: url)) } else { loadHome(web) }
    show(tabs.count - 1)
  }

  private func show(_ index: Int) {
    current = index
    let web = tabs[index]
    stage.subviews.forEach { $0.removeFromSuperview() }
    web.frame = stage.bounds
    web.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    stage.addSubview(web)
    observation = web.observe(\.estimatedProgress, options: [.initial, .new]) { [weak self] web, _ in
      self?.progress.progress = Float(web.estimatedProgress)
      self?.progress.isHidden = web.estimatedProgress >= 1
    }
    address.resignFirstResponder()
    refresh()
  }

  private func closeTab(_ index: Int) {
    let web = tabs.remove(at: index)
    web.removeFromSuperview()
    if current > index { current -= 1 }
    if tabs.isEmpty { newTab(nil) } else { show(min(current, tabs.count - 1)) }
    saveSession()
  }

  private func loadHome(_ web: WKWebView) {
    guard let file = homeFile, var parts = URLComponents(url: file, resolvingAgainstBaseURL: false) else { return }
    parts.fragment = "lang=\(appLanguage)&engine=\(engines[engine].key)"
    web.loadFileURL(parts.url ?? file, allowingReadAccessTo: file)
  }

  private func isWeb(_ url: URL) -> Bool {
    url.scheme == "http" || url.scheme == "https"
  }

  private func refresh() {
    tabButton.setTitle("\(tabs.count)", for: .normal)
    if !address.isFirstResponder {
      let url = visible.url
      address.text = url.map { isWeb($0) ? $0.absoluteString : "" } ?? ""
    }
  }

  private func saveSession() {
    store.set(tabs.map { $0.url.map { isWeb($0) ? $0.absoluteString : "" } ?? "" }, forKey: "session")
    store.set(current, forKey: "current")
  }

  // MARK: navigation

  func textFieldShouldReturn(_ field: UITextField) -> Bool {
    let text = (field.text ?? "").trimmingCharacters(in: .whitespaces)
    field.resignFirstResponder()
    if text.isEmpty { return true }
    var target: URL?
    if text.hasPrefix("http://") || text.hasPrefix("https://") {
      target = URL(string: text)
    } else if !text.contains(" ") && text.range(of: "^[^/]+\\.[A-Za-z]{2,}(:[0-9]+)?(/.*)?$", options: .regularExpression) != nil {
      target = URL(string: "https://" + text)
    }
    if target == nil {
      var allowed = CharacterSet.alphanumerics
      allowed.insert(charactersIn: "-._~")
      target = URL(string: engines[engine].search + (text.addingPercentEncoding(withAllowedCharacters: allowed) ?? ""))
    }
    if let target = target { visible.load(URLRequest(url: target)) }
    return true
  }

  func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
               decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
    guard let url = action.request.url, let scheme = url.scheme else { return decisionHandler(.cancel) }
    switch scheme {
    case "http", "https", "about", "blob", "data":
      decisionHandler(.allow)
    case "file":
      // Seule la page d'accueil embarquée est autorisée.
      decisionHandler(url.path == homeFile?.path ? .allow : .cancel)
    case "mailto", "tel":
      if action.navigationType == .linkActivated { UIApplication.shared.open(url) }
      decisionHandler(.cancel)
    default:
      decisionHandler(.cancel)
    }
  }

  func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
    if webView === tabs[current] { refresh() }
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    if webView === tabs[current] { refresh() }
    if let url = webView.url, isWeb(url) { remember("history", url.absoluteString, webView.title, max: 500) }
    saveSession()
  }

  func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
               for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
    if let url = action.request.url, isWeb(url) { newTab(url) }
    return nil
  }

  @objc private func goBack() {
    if visible.canGoBack { visible.goBack() } else if tabs.count > 1 { closeTab(current) }
  }

  // MARK: menus

  private func sheet(_ title: String?, anchor: UIView) -> UIAlertController {
    let sheet = UIAlertController(title: title, message: nil, preferredStyle: .actionSheet)
    sheet.popoverPresentationController?.sourceView = anchor
    sheet.popoverPresentationController?.sourceRect = anchor.bounds
    return sheet
  }

  private func add(_ sheet: UIAlertController, _ title: String, _ run: @escaping () -> Void) {
    sheet.addAction(UIAlertAction(title: title, style: .default) { _ in run() })
  }

  private func finish(_ sheet: UIAlertController) {
    sheet.addAction(UIAlertAction(title: L("cancel"), style: .cancel))
    present(sheet, animated: true)
  }

  @objc private func showTabs() {
    let list = sheet(L("tabs"), anchor: tabButton)
    for (i, web) in tabs.enumerated() {
      let title = (web.title?.isEmpty == false) ? web.title! : L("newtab")
      add(list, (i == current ? "\u{25C6} " : "") + title) { self.show(i) }
    }
    add(list, "+ " + L("newtab")) { self.newTab(nil) }
    list.addAction(UIAlertAction(title: L("close"), style: .destructive) { _ in self.closeTab(self.current) })
    finish(list)
  }

  @objc private func showMenu() {
    let menu = sheet(nil, anchor: menuButton)
    let web = visible
    add(menu, L("newtab")) { self.newTab(nil) }
    add(menu, L("reload")) { web.reload() }
    add(menu, L("forward")) { web.goForward() }
    if let url = web.url, isWeb(url) {
      add(menu, L("addbm")) { self.remember("bookmarks", url.absoluteString, web.title, max: 1000) }
      add(menu, L("share")) {
        let share = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        share.popoverPresentationController?.sourceView = self.menuButton
        self.present(share, animated: true)
      }
    }
    add(menu, L("bookmarks")) { self.showList("bookmarks") }
    add(menu, L("history")) { self.showList("history") }
    add(menu, L("desktop")) {
      let prefs = web.configuration.defaultWebpagePreferences!
      prefs.preferredContentMode = prefs.preferredContentMode == .desktop ? .recommended : .desktop
      web.reload()
    }
    add(menu, L("engine")) { self.chooseEngine() }
    add(menu, L("clear")) { self.clearData() }
    add(menu, L("updates")) { self.newTab(URL(string: releases)) }
    add(menu, L("about")) { self.about() }
    finish(menu)
  }

  private func chooseEngine() {
    let list = sheet(L("engine"), anchor: menuButton)
    for (i, item) in engines.enumerated() {
      add(list, (i == engine ? "\u{25C6} " : "") + item.name) {
        self.store.set(i, forKey: "engine")
        if let url = self.visible.url, url.isFileURL { self.loadHome(self.visible) }
      }
    }
    finish(list)
  }

  private func clearData() {
    let ask = sheet(L("clear"), anchor: menuButton)
    ask.addAction(UIAlertAction(title: L("remove"), style: .destructive) { _ in
      self.store.removeObject(forKey: "history")
      WKWebsiteDataStore.default().removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(),
                                              modifiedSince: .distantPast) {}
    })
    finish(ask)
  }

  private func about() {
    let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    let alert = UIAlertController(title: "RustNav " + version,
                                  message: L("local") + "\n\nTanox9090 \u{2014} MIT\ngithub.com/Tanox9090v2/RustNav",
                                  preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: L("close"), style: .cancel))
    present(alert, animated: true)
  }

  // MARK: favoris et historique

  private func entries(_ key: String) -> [Entry] {
    guard let data = store.data(forKey: key) else { return [] }
    return (try? JSONDecoder().decode([Entry].self, from: data)) ?? []
  }

  private func save(_ key: String, _ items: [Entry]) {
    store.set(try? JSONEncoder().encode(items), forKey: key)
  }

  /// Ajoute en tête d'une liste, sans doublon.
  private func remember(_ key: String, _ url: String, _ title: String?, max: Int) {
    var items = entries(key).filter { $0.url != url }
    items.insert(Entry(url: url, title: (title?.isEmpty == false) ? title! : url), at: 0)
    save(key, Array(items.prefix(max)))
  }

  private func showList(_ key: String) {
    let list = ListController(entries: entries(key))
    list.title = L(key)
    list.open = { [weak self] entry in
      if let url = URL(string: entry.url) { self?.visible.load(URLRequest(url: url)) }
    }
    list.changed = { [weak self] items in self?.save(key, items) }
    present(UINavigationController(rootViewController: list), animated: true)
  }
}

/// Liste des favoris ou de l'historique : toucher pour ouvrir, balayer pour supprimer.
final class ListController: UITableViewController {
  private var entries: [Entry]
  var open: ((Entry) -> Void)?
  var changed: (([Entry]) -> Void)?

  init(entries: [Entry]) {
    self.entries = entries
    super.init(style: .plain)
  }

  required init?(coder: NSCoder) { fatalError("init(coder:) inutilisé") }

  override func viewDidLoad() {
    super.viewDidLoad()
    navigationItem.rightBarButtonItem = UIBarButtonItem(title: L("close"), style: .done, target: self, action: #selector(close))
    if entries.isEmpty {
      let label = UILabel()
      label.text = L("empty")
      label.textAlignment = .center
      label.textColor = .secondaryLabel
      tableView.backgroundView = label
    }
  }

  @objc private func close() { dismiss(animated: true) }

  override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { entries.count }

  override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
    let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
    cell.textLabel?.text = entries[path.row].title
    cell.detailTextLabel?.text = entries[path.row].url
    cell.detailTextLabel?.textColor = .secondaryLabel
    return cell
  }

  override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
    let entry = entries[path.row]
    dismiss(animated: true) { self.open?(entry) }
  }

  override func tableView(_ tableView: UITableView, commit style: UITableViewCell.EditingStyle, forRowAt path: IndexPath) {
    guard style == .delete else { return }
    entries.remove(at: path.row)
    tableView.deleteRows(at: [path], with: .automatic)
    changed?(entries)
  }
}
