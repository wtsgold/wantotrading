// SPDX-License-Identifier: AGPL-3.0-only
import {CandleChart} from './chart.mjs';
export class StudyChart extends CandleChart {
 constructor(canvas,result,options={}){super(canvas,{...options,indicators:[]});this.studyResults=[result];this.setBars(result.bars,result.symbol.id+'|'+result.tf);}
}
