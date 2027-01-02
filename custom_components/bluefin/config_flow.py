"""Set up an independent Bluefin session for Home Assistant."""

import voluptuous as vol
from homeassistant import config_entries
from homeassistant.core import callback
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.selector import (
    TextSelector,
    TextSelectorConfig,
    TextSelectorType,
)

from .api import DOMAIN, Client, InvalidAuth, Unavailable, login


class BluefinFlow(config_entries.ConfigFlow, domain=DOMAIN):
    VERSION = 1

    @staticmethod
    @callback
    def async_get_options_flow(config_entry):
        return BluefinOptions()

    async def async_step_user(self, user_input=None):
        return await self._configure("user", user_input)

    async def async_step_reauth(self, entry_data):
        return await self.async_step_reauth_confirm()

    async def async_step_reauth_confirm(self, user_input=None):
        return await self._configure("reauth_confirm", user_input)

    async def _configure(self, step, form):
        entry = self._get_reauth_entry() if step == "reauth_confirm" else None
        errors = {}
        if form is not None:
            http = async_get_clientsession(self.hass)
            try:
                data = await login(
                    http, {**form, "url": entry.data["url"]} if entry else form
                )
            except ValueError:
                errors["base"] = "invalid_url"
            except InvalidAuth:
                errors["base"] = "invalid_auth"
            except Unavailable:
                errors["base"] = "cannot_connect"
            else:
                unique_id = f"{data['server_id']}:{data['user_id']}"
                existing = await self.async_set_unique_id(
                    unique_id, raise_on_progress=False
                )
                if entry:
                    if entry.unique_id != unique_id:
                        await Client(http, data).logout()
                        return self.async_abort(reason="wrong_account")
                    return self.async_update_reload_and_abort(entry, data_updates=data)
                if existing:
                    await Client(http, data).logout()
                    return self.async_abort(reason="already_configured")
                return self.async_create_entry(
                    title="Bluefin",
                    data=data,
                    options={
                        k: form.get(k, False)
                        for k in ("controls", "search", "commercials")
                    },
                )

        fields = {}
        if not entry:
            fields[vol.Required("url")] = str
            for key in ("controls", "search", "commercials"):
                fields[vol.Required(key, default=False)] = bool
        fields[vol.Required("username")] = str
        fields[vol.Required("password")] = TextSelector(
            TextSelectorConfig(type=TextSelectorType.PASSWORD)
        )
        return self.async_show_form(
            step_id=step, data_schema=vol.Schema(fields), errors=errors
        )


class BluefinOptions(config_entries.OptionsFlowWithReload):
    async def async_step_init(self, user_input=None):
        if user_input is not None:
            return self.async_create_entry(data=user_input)
        return self.async_show_form(
            step_id="init",
            data_schema=vol.Schema(
                {
                    vol.Required(
                        key, default=self.config_entry.options.get(key, False)
                    ): bool
                    for key in ("controls", "search", "commercials")
                }
            ),
        )
