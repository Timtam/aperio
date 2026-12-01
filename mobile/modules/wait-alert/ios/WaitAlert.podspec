Pod::Spec.new do |s|
  s.name           = 'WaitAlert'
  s.version        = '1.0.0'
  s.summary        = 'A native "please wait" alert for Aperio, opened and closed from code'
  s.description    = 'A system alert without buttons that says a long call is under way, in its own window above any sheet, and closes when the caller is done.'
  s.author         = 'Aperio Contributors'
  s.homepage       = 'https://github.com/Timtam/aperio'
  s.platforms      = {
    :ios => '16.4'
  }
  s.source         = { git: '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = '*.swift'

  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
  }
end
