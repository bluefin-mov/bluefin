'use strict'
// Edit only the working copy of the pinned runtime. The preview is unsigned.
const fs = require('node:fs')
const path = require('node:path')
const {NtExecutable, NtExecutableResource, Data, Resource} = require('resedit')
const [file, icons, version] = process.argv.slice(2)
const exe = NtExecutable.from(fs.readFileSync(file), {ignoreCert:true})
const resources = NtExecutableResource.from(exe)
const {entries} = resources
const artwork = [16, 32, 64, 128, 256].map(size => {
  const png = size === 64 ? 'Icon-32@2x.png' : 'Icon-' + size + '@1x.png'
  return Data.RawIconItem.from(fs.readFileSync(path.join(icons, png)), size, size, 32)
})
const [group] = Resource.IconGroupEntry.fromEntries(entries)
Resource.IconGroupEntry.replaceIconsForResource(entries, group.id, group.lang, artwork)
const [info] = Resource.VersionInfo.fromEntries(entries)
const [major, minor, patch] = version.split('.').map(Number)
for (const lang of info.getAllLanguagesForStringValues()) {
  info.setFileVersion(major, minor, patch, 0, lang.lang)
  info.setProductVersion(major, minor, patch, 0, lang.lang)
  info.setStringValues(lang, {
    FileDescription:'Bluefin', ProductName:'Bluefin', InternalName:'Bluefin',
    CompanyName:'Bluefin', OriginalFilename:'Bluefin.exe'
  })
}
info.outputToResourceEntries(entries)
resources.outputResource(exe)
fs.writeFileSync(file, Buffer.from(exe.generate()))
