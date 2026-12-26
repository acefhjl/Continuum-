# The app's own XcodeGen project with the simulator checks added: what a simulator cannot run is
# left out, and a test bundle hosted in the app is put in.
# Usage: project.rb project.yml OUT.yml AppChecks.swift
require "yaml"

from, to, checks = ARGV
project = YAML.load_file(from)
app = project["targets"].fetch("Continuum")
project["targets"] = { "Continuum" => app }
app["dependencies"] = app["dependencies"].select { |d| d["framework"].to_s.start_with? "build/lib/continuum_" }
                                         .reject { |d| d["framework"].include? "symbian" }
abort "the project embeds #{app["dependencies"].size} own cores, not 6" unless app["dependencies"].size == 6
%w[preBuildScripts postBuildScripts postCompileScripts].each { |k| app.delete k }
app["settings"]["base"]["ENABLE_TESTABILITY"] = "YES"
project["schemes"]["Continuum"]["test"] = { "config" => "Release", "targets" => ["AppChecks"] }
project["targets"]["AppChecks"] = {
  "type" => "bundle.unit-test",
  "platform" => "iOS",
  "sources" => [{ "path" => checks }],
  "dependencies" => [{ "target" => "Continuum" }],
  "settings" => { "base" => {
    "GENERATE_INFOPLIST_FILE" => "YES",
    "PRODUCT_BUNDLE_IDENTIFIER" => "dev.continuum.app.checks",
    "TEST_HOST" => "$(BUILT_PRODUCTS_DIR)/Continuum.app/Continuum",
    "BUNDLE_LOADER" => "$(TEST_HOST)",
    "SWIFT_INCLUDE_PATHS" => "$(SRCROOT)/build/Generated",
    "HEADER_SEARCH_PATHS" => "$(inherited) $(SRCROOT)/build/Generated $(SRCROOT)/build/smb/include",
  } },
}
File.write to, YAML.dump(project)
