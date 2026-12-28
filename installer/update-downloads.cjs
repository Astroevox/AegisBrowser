// Esegue la barra vera in Chromium con un canale IPC di prova.
const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium, shell } = require('./verify.cjs')

async function check(page) {
  const offer = () =>
    page.evaluate(() =>
      updateResult(
        { state: 'new', version: 'v1.0.0', url: 'https://example.org/' },
        false,
      ),
    )
  const commands = () =>
    page.evaluate(() => sent.filter(([op]) => op === 'updateInstall'))
  await page.click('#downloadButton')
  await offer()
  assert.equal(
    await page.getAttribute('#downloadButton', 'aria-expanded'),
    'false',
  )
  await page.click('#updateLater')
  assert.deepEqual(await commands(), [])
  await page.click('#more')
  await page.click('#sheet [title="Aggiorna AegisBrowser"]')
  assert.ok(await page.isVisible('#updateDialog'))
  assert.deepEqual(await commands(), [])
  await page.click('#updateOpen')
  assert.deepEqual(await commands(), [['updateInstall', 1, 'v1.0.0']])
  assert.equal(await page.locator('.tab').count(), 1)
  assert.ok(await page.isDisabled('#updateOpen'))
  await page.evaluate(() => updateProgress('downloading', 47))
  assert.match(await page.getAttribute('#downloadButton', 'aria-label'), /47%/)
  assert.equal(
    await page.locator('#updateProgress').evaluate((el) => el.value),
    47,
  )
  await page.keyboard.press('Escape')
  assert.ok(await page.isVisible('#updateDialog'))
  // Le scorciatoie provenienti anche da una pagina non devono chiudere Aegis.
  await page.keyboard.press('Control+t')
  assert.equal(await page.locator('.tab').count(), 1)
  assert.equal(await page.evaluate(() => shortcut('w', false)), false)
  assert.equal(
    await page.evaluate(() => sent.some(([op]) => op === 'quit')),
    false,
  )
  await page.evaluate(() =>
    updateProgress('error', null, 'Pacchetto non valido'),
  )
  assert.equal(await page.textContent('#updateOpen'), 'Riprova')
  assert.equal(
    await page.getAttribute('#downloadButton', 'aria-label'),
    'Download',
  )
  await page.click('#updateOpen')
  assert.equal((await commands()).length, 2)
  await page.evaluate(() => updateProgress('installing'))
  assert.match(await page.textContent('#updateText'), /Installazione/)
  await page.evaluate(() => updateProgress('error'))
  await page.click('#updateLater')

  const transfer = (state, received, key = 7) =>
    page.evaluate(
      ([state, received, key]) =>
        downloadEvent({
          run: 13,
          key,
          name: 'Cpu_role_icon (1).png',
          path: 'C:/test.png',
          state,
          received,
          total: 1794,
        }),
      [state, received, key],
    )
  await transfer('running', 897)
  const button = page.locator('#downloadButton')
  assert.ok(await button.isVisible())
  assert.match(await button.getAttribute('aria-label'), /50%/)
  assert.ok(
    await button.evaluate(
      (el) => el.getAnimations({ subtree: true }).length > 0,
    ),
  )
  await button.click()
  assert.match(await page.innerText('#sheet'), /Cpu_role_icon \(1\).png/)
  assert.match(await page.innerText('#sheet'), /50%/)
  await transfer('done', 1794)
  assert.match(await page.innerText('#sheet'), /1.794 B · Fine/)
  assert.equal(await page.locator('#sheet .downloadRow').count(), 1)
  await page.click('#sheet [title="Mostra nella cartella"]')
  assert.deepEqual(await page.evaluate(() => sent.at(-1)), [
    'downloadReveal',
    1,
    'C:/test.png',
  ])

  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.evaluate(() => {
    downloadEvent({
      run: 13,
      key: 8,
      name: '<img src=x>.zip',
      path: 'a',
      state: 'running',
      total: -1,
      received: 0,
    })
    downloadEvent({
      run: 13,
      key: 9,
      name: 'Archivio.zip',
      path: 'b',
      state: 'running',
      total: 0,
      received: 3,
    })
  })
  assert.match(await button.getAttribute('aria-label'), /2 download in corso/)
  assert.equal(
    await button.evaluate((el) => el.getAnimations({ subtree: true }).length),
    0,
  )
  await button.click()
  assert.equal(await page.locator('#sheet progress:not([value])').count(), 2)
  assert.equal(await page.locator('#sheet img').count(), 0)
  await page.evaluate(() => {
    const active = { run: 13, state: 'running', total: 100 }
    downloadEvent({
      ...active,
      key: 9,
      name: 'Archivio.zip',
      path: 'b',
      received: 25,
    })
    downloadEvent({
      ...active,
      key: 8,
      name: '<img src=x>.zip',
      path: 'a',
      received: 75,
    })
  })
  assert.match(
    await button.getAttribute('aria-label'),
    /2 download in corso · 50%/,
  )
  assert.equal(await page.locator('#sheet progress[value]').count(), 2)
  await page.locator('#sheet [title="Annulla download"]').first().click()
  assert.deepEqual(await page.evaluate(() => sent.at(-1)), [
    'downloadCancel',
    1,
    '9',
  ])
  await page.evaluate(() => {
    for (const [key, state] of [
      [8, 'failed'],
      [9, 'cancelled'],
    ])
      downloadEvent({ run: 13, key, name: 'Archivio.zip', path: 'file', state })
  })
  await button.click()
  assert.match(await page.innerText('#sheet'), /Annullato[\s\S]*Interrotto/)
  assert.equal(await page.locator('#sheet progress').count(), 0)
  await page.keyboard.press('Escape')
  assert.equal(await button.getAttribute('aria-expanded'), 'false')
  await button.click()
  await page.click('#sheet .allDownloads')
  assert.equal(await page.locator('#downloadList .row').count(), 3)
  await page.reload()
  await page.waitForSelector('.tab.active')
  await button.click()
  assert.equal(await page.locator('#sheet .downloadRow').count(), 3)
  await page.keyboard.press('Escape')
  // WebView2 non mostra il proprio avviso. Anche un errore deve essere visibile.
  await page.evaluate(() =>
    downloadEvent({
      run: 13,
      key: 70,
      name: 'incompleto.pdf',
      state: 'failed',
      path: 'file',
    }),
  )
  assert.match(
    await page.innerText('#sheet'),
    /incompleto\.pdf[\s\S]*Interrotto/,
  )
  assert.equal(await page.locator('#sheet button').count(), 0)
  await page.evaluate(() => {
    for (const key of [71, 72])
      downloadEvent({
        run: 13,
        key,
        name: key + '.txt',
        path: 'file',
        state: 'done',
        received: 10,
      })
  })
  assert.match(await page.innerText('#sheet'), /72\.txt/)
  assert.equal(await page.locator('#sheet .downloadRow').count(), 1)
  await page.setViewportSize({ width: 640, height: 460 })
  await page.waitForFunction(() => window.innerWidth === 640 && !menuActive)
  await button.click()
  assert.equal(await page.locator('#sheet .downloadRow').count(), 5)
  assert.ok(
    await page
      .locator('#sheet .downloadRows')
      .evaluate((el) => el.scrollHeight <= el.clientHeight + 1),
  )
  // Un nuovo file in cima all'elenco non deve spostare l'azione già selezionata.
  await page.locator('#sheet [title="Mostra nella cartella"]').first().focus()
  await transfer('running', 30, 73)
  assert.equal(
    await page.evaluate(() => document.activeElement.title),
    'Mostra nella cartella',
  )
  assert.match(
    await page.evaluate(() => document.activeElement.parentElement.innerText),
    /72\.txt/,
  )
  // Un download appena finito deve restare visibile anche con cinque attivi.
  for (const key of [74, 75, 76, 77, 78]) await transfer('running', 10, key)
  await transfer('done', 1794, 73)
  assert.equal(await page.locator('#sheet .downloadRow').count(), 5)
  assert.match(
    await page.locator('#sheet .downloadRow').first().innerText(),
    /1.794 B · Fine/,
  )
  assert.match(await button.getAttribute('aria-label'), /5 download in corso/)
  // Un feed personalizzato può aprire solo la pagina, senza avviare il setup.
  await page.evaluate(() =>
    updateResult(
      { state: 'manual', version: 'v1.2.0', url: 'https://example.org/' },
      true,
    ),
  )
  assert.equal(await page.textContent('#updateOpen'), 'Apri pagina')
  await page.click('#updateOpen')
  assert.deepEqual(await commands(), [])
  assert.equal(
    await page.evaluate(() => tabUrl(current())),
    'https://example.org/',
  )
}

;(async () => {
  const browser = await chromium.launch({
    executablePath: path.join(
      process.env.ProgramFiles,
      'Google/Chrome/Application/chrome.exe',
    ),
  })
  try {
    const { page, faults } = await shell(browser, 1100, 705, 'dark', 1)
    await check(page)
    assert.deepEqual(faults, [])
    console.log('Aggiornamenti e download OK')
  } finally {
    await browser.close()
  }
})().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
