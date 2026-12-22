conf = configuration_data({'app_id': app_id, 'bindir': bindir, 'version': meson.project_version()})

desktop = i18n.merge_file(
  input: configure_file(input: app_id + '.desktop.in', output: app_id + '.desktop.in', configuration: conf),
  output: app_id + '.desktop',
  type: 'desktop',
  po_dir: '../po',
  install: true,
  install_dir: datadir / 'applications',
)

metainfo = i18n.merge_file(
  input: configure_file(input: app_id + '.metainfo.xml.in', output: app_id + '.metainfo.xml.in', configuration: conf),
  output: app_id + '.metainfo.xml',
  po_dir: '../po',
  install: true,
  install_dir: datadir / 'metainfo',
)

configure_file(
  input: app_id + '.service.in',
  output: app_id + '.service',
  configuration: conf,
  install: true,
  install_dir: datadir / 'dbus-1' / 'services',
)

install_data(app_id + '.search-provider.ini', install_dir: datadir / 'gnome-shell' / 'search-providers')
install_data(app_id + '.gschema.xml', install_dir: datadir / 'glib-2.0' / 'schemas')
install_subdir('icons/hicolor', install_dir: datadir / 'icons')

desktop_validate = find_program('desktop-file-validate', required: false)
if desktop_validate.found()
  test('validate-desktop', desktop_validate, args: [desktop])
endif

appstreamcli = find_program('appstreamcli', required: false)
if appstreamcli.found()
  test('validate-metainfo', appstreamcli, args: ['validate', '--no-net', '--strict', '--explain', metainfo])
endif

test(
  'desktop-integration',
  find_program('python3'),
  args: [
    files('../build-aux/check-desktop.py'),
    app_id,
    meson.project_version(),
    desktop,
    metainfo,
  ],
)

test(
  'validate-schema',
  find_program('glib-compile-schemas'),
  args: ['--strict', '--dry-run', meson.current_source_dir()],
)
