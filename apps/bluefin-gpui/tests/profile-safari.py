"""Test the shipped website with a fresh, isolated Safari automation window."""
from selenium import webdriver
from selenium.webdriver.common.by import By
from selenium.webdriver.support.ui import WebDriverWait

with webdriver.Safari() as browser:
    wait = WebDriverWait(browser, 45)
    def find(selector):
        return wait.until(lambda driver: driver.find_element(By.CSS_SELECTOR, selector))
    browser.get('https://bluefin.mov/')
    assert find('#install').text == 'Add to Home Screen'
    find('#install').click()
    assert find('#desktop-file').get_attribute('href').endswith('/desktop.bin')
    find('#install-guide .done').click()
    assert find('#unlock').is_enabled()
    assert not browser.find_elements(By.CSS_SELECTOR, 'input[type=password]')
    # SafariDriver has no virtual authenticator. Exercise the browser's
    # unsupported-provider path without prompting for a personal passkey.
    browser.execute_script("""
      Object.defineProperty(navigator.credentials, 'create', {value:async () => {
        throw new DOMException('Unavailable','NotSupportedError')
      }})
    """)
    find('#unlock').click()
    find('#notice:not(:empty)')
    assert not browser.find_elements(By.CSS_SELECTOR, 'body > canvas')
    print('Safari',browser.capabilities['browserVersion'],'download and passkey gate passed')
