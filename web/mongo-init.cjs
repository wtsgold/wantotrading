// SPDX-License-Identifier: AGPL-3.0-only
// Executed by the official Mongo image only on a new, isolated database volume.
db.getSiblingDB('wantotrading_web').createUser({user:'wantoweb',pwd:process.env.WANTO_MONGO_PASSWORD,roles:[{role:'readWrite',db:'wantotrading_web'}]});
